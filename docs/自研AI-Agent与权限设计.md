# 自研 AI Agent 与权限设计

> buffTerm 内置的 AI Agent 编排层为**手写实现**（不依赖 LangChain / OpenAI Agents SDK / Vercel AI SDK 等框架）：SSE 流式解析 → 工具调用循环 → 审批拦截 → 审计留痕全部自研。本文档描述 Agent 运行时、审批与安全级别、工具集、审计与 AI 平台配置。
>
> **2026-10 安全策略更新**：`smart` 的自动执行已改为默认拒绝的安全只读白名单（`is_safe_readonly_command`），敏感路径、解释器、脚本、管道、重定向和未知命令都需要审批；下文旧图/判定代码为历史实现，以 `safety.rs` 为准。

## 4. AI Agent 运行时（agent.rs）——自研实现

### 4.0 自研，而不是套用 Agent 框架

核心的 Agent 循环（`run_agent_loop`）是**手写的**，没有引入 LangChain、OpenAI Agents SDK、Vercel AI SDK 等框架。原因：

1. **工具调用循环本身很简单**：一次请求 → 解析出工具调用 → 执行 → 结果回填 → 再来一轮，骨架只需几百行；
2. **产品级控制点必须插在循环内部**：审批拦截、审计日志、输出脱敏、按主机隔离历史、模型热切换——这些都需要在“模型返回 → 工具执行”之间精确拦截，自研可以直接在关键路径上写代码；
3. **只依赖 OpenAI 兼容协议**：标准 `chat/completions + tools`，因此 DeepSeek、通义、Kimi、Ollama、OpenAI 天然通用；
4. **可控与可调试**：流解析、工具归组、审批等待、错误提取都是自己的代码，出问题可直接定位。

这里的“自研”指**自研 Agent 编排层**，底层仍调用各家模型的 chat completions 接口。

### 4.1 设计思想

- **循环即状态机**：一轮 = 请求 → 流式解析 → 判定 → 审批 → 执行 → 回填 → 再请求，直到模型不再调用工具；
- **流式优先**：SSE 增量解析，文本边到边显示，工具调用按 `index` 归组、增量拼接 `arguments`；
- **审批是硬拦截，不是软约束**：工具执行前用 `mpsc` 通道同步等待用户决定，模型无法绕过；拒绝后把“用户拒绝执行”作为工具结果回填，让模型调整方案；
- **可观测**：每个工具调用都落审计日志（命令、审批方式、结果、耗时）；
- **模型无关 + 配置驱动**：模型名每次请求都从激活配置读取，会话内切换立刻生效；
- **容错**：轮次上限（单批默认 100 轮，可在 AI 配置中调整）达到后暂停询问是否继续、审批 10 分钟超时、流尾残留数据处理、非 2xx 响应提取 `error.message`；
- **上下文预算**：canonical history 在内存中不原地裁剪，每次请求前按激活模型的 `context_window` 构建发送视图，任务台账优先保留；
- **工具名契约**：系统提示词明确工具名白名单；解析层对模型漏填名称做参数推断（`command` → `exec_command`、`path` → `read_file`），并对常见别名归一化（`ls/listdir/list_directory` → `list_dir` 等），降低模型幻觉导致的调用失败。

```mermaid
flowchart TD
  S[agent_chat 入口] --> H[恢复/新建会话历史]
  H --> REQ[请求模型: messages + tools]
  REQ --> SSE[SSE 流式解析]
  SSE --> TC{有工具调用?}
  TC -->|否| DONE[写入历史 → ai:done 结束]
  TC -->|是| T[逐个工具]
  T --> AP{需要审批?}
  AP -->|是| WAIT[等待用户审批 mpsc]
  WAIT -->|拒绝| FB1[回填: 用户拒绝执行]
  WAIT -->|批准| EXEC
  AP -->|否| EXEC[execute_tool 执行]
  EXEC --> AUDIT[写审计日志]
  AUDIT --> FB2[结果回填历史]
  FB1 --> NEXT[下一轮]
  FB2 --> NEXT
  NEXT --> ITER{达到本批轮次上限?}
  ITER -->|否| REQ
  ITER -->|是| ASK[暂停 → ai:rounds-exhausted]
  ASK -->|继续| REQ
  ASK -->|停止/超时| DONE2[ai:done 结束]
```

### 4.2 代码案例（真实摘录）

**① 工具循环骨架**（`run_agent_loop`，已精简）

```rust
// 单批轮次上限可配置（settings: ai_max_tool_rounds，默认 100）
let batch = db.get_ai_max_tool_rounds().unwrap_or(default_max_tool_rounds());
let mut round_limit = batch;
loop {
    if iterations >= round_limit {
        // 达到上限不报错中断，而是暂停询问是否继续下一批
        match wait_continue_decision(app, session_id, &mut rx, iterations, batch).await {
            ContinueDecision::Continue => round_limit += batch,
            ContinueDecision::Stop => return Ok(()),
        }
    }
    iterations += 1;
    if let Ok(Control::Cancel) = rx.try_recv() { return Ok(()); }   // 用户点停止

    // 1. 请求：历史 + 工具 schema 发给模型
    let resp = client.post(url).bearer_auth(api_key)
        .json(&json!({ "model": model, "messages": history,
                       "stream": true, "tools": tools_schema() }))
        .send().await?;

    // 2. 解析 SSE，得到文本与工具调用（按 index 归组）
    let (content, tool_calls) = parse_stream(resp).await?;

    if tool_calls.is_empty() {
        history.push(json!({ "role": "assistant", "content": content }));
        app.emit("ai:done", ...);
        return Ok(());                       // 模型直接回答，本轮结束
    }
    history.push(assistant_with_tool_calls(content, &tool_calls));

    // 3. 逐个工具：审批 → 执行 → 回填 → 审计
    for call in tool_calls {
        if need_approval(call, permission_mode, &danger_rules) {
            wait_approval(&rx, &call)?;     // 硬拦截，见案例③
        }
        let output = execute_tool(host, &call.name, &call.args);
        insert_audit(db, session_id, host, &call, ...);  // 每个调用都留痕
        history.push(tool_result(call.id, output));
    }
    // 4. 带着工具结果进入下一轮，让模型总结
}
```

**② SSE 增量解析**（`apply_delta`，真实代码节选）

```rust
fn apply_delta(delta: &Value, content: &mut String,
               tool_calls: &mut HashMap<usize, ToolCallAcc>, ...) {
    if let Some(t) = delta["content"].as_str() {
        content.push_str(t);                      // 文本增量 → 前端流式展示
        app.emit("ai:stream", AiStream { session_id, delta: t.to_string() });
    }
    if let Some(calls) = delta["tool_calls"].as_array() {
        for call in calls {
            let index = call["index"].as_u64().unwrap_or(0) as usize;
            let acc = tool_calls.entry(index).or_default();
            if let Some(id) = call["id"].as_str()      { acc.id = id.into(); }
            if let Some(name) = call["function"]["name"].as_str() { acc.name = name.into(); }
            if let Some(args) = call["function"]["arguments"].as_str() {
                acc.args.push_str(args);              // arguments 是增量 JSON 片段
            }
        }
    }
}
```

**③ 审批等待（硬拦截）**（真实代码节选）

```rust
let decision = loop {
    match tokio::time::timeout(Duration::from_secs(600), rx.recv()).await {
        Err(_) => return Err("等待审批超时".into()),
        Ok(None) => return Err("会话已结束".into()),
        Ok(Some(Control::Cancel)) => return Ok(()),   // 用户中断
        Ok(Some(Control::Approve { tool_call_id, allow }))
            if tool_call_id == acc.id => break allow,
        Ok(Some(Control::Approve { .. })) => continue, // 丢弃过期审批
    }
};
```

前端按钮 → `agent_approve(session_id, tool_call_id, allow)` → 通道投递；后端收到匹配的 `tool_call_id` 才放行，避免多工具调用时审批错位。

**④ 智能审核判定**（真实代码节选）

```rust
let need_approval = match permission_mode {
    PermissionMode::All  => true,                // 全部审核
    PermissionMode::None => false,               // 全部放行
    PermissionMode::Smart => {                   // 智能审核
        if acc.name != "exec_command" { false }  // 只读工具自动执行
        else {
            let marked = args["requires_approval"].as_bool().unwrap_or(false);
            let c = command.to_ascii_lowercase();
            marked                                       // 模型自判危险
                || is_dangerous(command)                 // 内置危险模式
                || danger_rules.iter().any(|p| c.contains(&p.to_ascii_lowercase()))
        }                                          // 用户自定义规则（子串匹配）
    }
};
```

**⑤ 身份提示词注入**（`system_prompt`，节选）

```rust
format!(
    "你是 buffTerm……\n\
     当前由 {} 平台提供能力，当前配置的底层模型是 {}。\n\
     ……\n\
     5. 身份说明：当用户询问“你是什么模型/你由谁开发”时，如实回答你由 {} 驱动、
        配置的模型为 {}；不要声称自己是任何其他 AI 助手（如 ChatGPT、Claude、Gemini 等），
        也不要编造版本号或开发厂商信息。",
    provider.name, model, provider.name, model
)
```

### 4.3 请求流程

1. `agent_chat(session_id, conversation_id, message, permission_mode)`：
   - 安全级别为强类型 `PermissionMode`（`all` / `smart` / `none`），由前端传入；
   - 取该会话的主机、启用的 AI 平台、**激活模型**（`ai_models.is_active`，无激活则取第一个）、钥匙串里的 API Key；
   - 取自定义审核规则；按对话 id 加载历史（首轮注入系统提示词）；canonical history 只追加不裁剪，每次请求前按模型窗口生成发送视图；
   - 每台主机支持多个历史对话，持久化在 `ai_conversations` 表（历史 / 任务台账 / 压缩记忆 / 标题 / 时间）；用户消息与循环中的消息实时同步进内存对话，循环结束经租约校验对话代数后整体写回并落库；
   - 删除对话会取消其正在运行的循环、移除条目并递增代数，旧循环结束后不再写回过期历史；主机删除或连接信息变更时级联清理该主机的全部对话；
   - 前端通过 `list_conversations(host_id)` 展示历史对话列表，通过 `get_conversation_state(host_id, conversation_id)` 恢复单个对话的消息、工具卡片、任务台账以及进行中的实时快照（流式正文 / 待审批或执行中的工具 / 轮次确认），切换标签或切回主机后可继续看到并操作进行中的对话；
2. 循环调用 OpenAI 兼容接口（`POST {base_url}/chat/completions`，`stream: true`）：
   - 解析 SSE `data:` 行，累积 `content` 与按 index 归组的 `tool_calls`（id / name / arguments 增量拼接）；
   - 处理流结束时缓冲区残留的未换行数据，避免最后一段内容丢失；
   - 无工具调用 → 写入历史，发 `ai:done`，结束；有工具调用 → 审批 → 执行 → 回填 → 进入下一轮；
3. 单条消息的模型往返轮次按**单批上限**（`settings.ai_max_tool_rounds`，默认 **100 轮**）计数；
   达到上限时下发 `ai:rounds-exhausted` 暂停并等待用户选择，点「继续」追加一批（再 100 轮），
   点「停止」或等待 10 分钟超时则发 `ai:done` 正常结束（不再报错中断）。

```mermaid
sequenceDiagram
  participant UI as 前端
  participant AG as agent.rs
  participant CH as mpsc 通道
  UI->>AG: agent_chat(session, conversation, msg, permission)
  AG->>AG: 模型返回 tool_call
  AG->>UI: ai:tool state=request（等待审批）
  AG->>CH: rx.recv() 同步等待
  UI->>AG: agent_approve(conversation, tool_call_id, allow)
  AG->>CH: Control::Approve 投递
  AG-->>UI: ai:tool state=approved/denied
  AG->>AG: 执行工具 / 回填结果
  AG-->>UI: ai:tool state=result + ai:stream
```

### 4.3.1 上下文预算、压缩与用量

- **发送视图**：每次请求前由 `build_context_view` 按激活模型的 `context_window` 预算组装 messages；canonical history 在内存中完整保留，不做原地裁剪；
- **整轮边界**：以「assistant（含 tool_calls）+ 全部 tool 结果」为一轮整体裁剪，tool_call / tool 结果对不会被拆散；
- **保留优先级**：system + 任务台账 > 任务锚点（用户原始诉求）> 最近窗口 > 旧轮次确定性摘要（规则抽取，不依赖模型总结）；
- **overflow 兜底**：平台返回 context overflow 错误时按 50% 窗口重建视图重试一次；
- **用量统计**：优先使用平台返回的 `prompt_tokens` 实测值；平台不返回时本地估算，并按模型 EMA 校准，切换模型立即按完整历史重新估算。

`update_task_plan` 写入的任务台账每轮注入发送视图且优先级最高，不会因历史压缩丢失，多步任务在长会话中仍能保持方向。

### 4.3.2 中断一致性与同主机并发

- **中断必回填**：`assistant（含 tool_calls）` 一旦写入历史，其后的每次提前返回（循环顶部的取消检查、审批等待中的取消 / 会话结束、工具执行中的取消）都会先为尚未回填的调用补一条 `role: tool` 消息，避免留下没有结果的 `tool_calls`——OpenAI 兼容平台会直接拒绝这种历史（400）；
- **入口自愈**：`agent_chat` 读取历史后先跑一次 `repair_dangling_tool_calls`，为历史上已存在的悬挂调用插入占位结果，旧版本残留的会话也能继续对话；
- **取消即终止**：工具执行期间点「停止」会触发 `CancellationToken`，SSH 层向远端进程发送 `SIGTERM` 并关闭通道，不再只断开本地连接把命令留在服务器上继续跑；取消导致的错误不重连、不重试（避免被取消的命令再执行一遍）；
- **网络阶段可中断**：HTTP 发送（连接 / 上传 / 等首字节）与流式读取都参与 `select!`，点「停止」不必等响应头或当前数据块返回；
- **执行顺序确定**：`tool_calls` 按流内 `index` 用 `BTreeMap` 归组，执行顺序与模型声明一致；模型不下发 `id` 时补本地 `call_{index}`，保证审批回执匹配与结果配对消歧；
- **同主机互斥**：同一主机同一时刻只允许一个 agent 循环（同一主机的多个对话共享该约束；否则两个循环各自读副本→整段写回会互相覆盖历史）。新消息会等待旧循环释放（最多 10 秒，覆盖停止 / 删除后旧循环退出的窗口），超时才提示「该主机已有正在进行的 AI 对话」；前端在历史对话列表中标记正在运行的对话，当前对话空闲时对其他运行中对话给出切换入口；
- **流式超时语义**：请求超时为「连接 15 秒 + 相邻数据块空闲 120 秒」（`read_timeout`），而不是整个响应的总时长，长回复不会被整体打断。

### 4.4 审批与安全级别

| 级别 | 行为 |
| --- | --- |
| `all`（全部审核） | 每个工具调用都等待用户批准 |
| `none`（全部放行） | 直接执行，不弹审批 |
| `smart`（智能审核） | 只读工具自动执行；`exec_command` 满足任一条件则需审批 |

智能审核判定（四者 OR）：

1. 模型在工具参数里标记 `requires_approval: true`；
2. 命令命中内置危险模式（`rm -rf`、`mkfs`、`iptables`、`systemctl stop/restart/disable/mask`、`shutdown`、`reboot`、`chmod -R`、`dd if=`、`drop database` 等）；
3. 命令包含任意自定义规则（**不区分大小写的子串匹配**，无需通配符）；
4. `is_write_operation` 判定为写操作（修改 / 删除 / 安装 / 下载 / 重定向写入等）。

```mermaid
flowchart TD
  CALL[工具调用] --> MODE{安全级别}
  MODE -->|all 全部审核| APP1[审批]
  MODE -->|none 全部放行| EXEC1[直接执行]
  MODE -->|smart 智能审核| SMART{exec_command?}
  SMART -->|否 只读工具| EXEC1
  SMART -->|是| C1{requires_approval?}
  C1 -->|是| APP1
  C1 -->|否| C2{命中内置危险模式?}
  C2 -->|是| APP1
  C2 -->|否| C3{命中自定义规则?}
  C3 -->|是| APP1
  C3 -->|否| C4{is_write_operation?}
  C4 -->|是| APP1
  C4 -->|否| EXEC1
```

### 4.5 工具集

| 工具 | 参数 | 说明 |
| --- | --- | --- |
| `exec_command` | command, timeout_secs, requires_approval | 执行 shell 命令 |
| `read_file` | path | `cat` 读文件 |
| `list_dir` | path | `ls -lah` 列目录 |
| `resource_usage` | — | df / free / uptime / TOP 进程汇总 |
| `query_history` | metric, window_hours, granularity | 查询历史指标趋势（斜率、外推预测），见 4.5.1 |
| `update_task_plan` | goal, constraints, completed, pending, failed, current_step | 本地任务台账（目标 / 约束 / 进度 / 失败尝试），不访问服务器、免审批 |

`exec_command` 的 `command` 原样作为远端 shell 命令执行；`read_file` / `list_dir` 的 `path` 经单引号安全转义（`'` → `'\''`）后拼入远端命令。exec 底层区分 stdout / stderr，输出统一脱敏（AK/SK、密钥、口令、私钥块）后截断（最长 8000 字符，超出部分丢弃并附"输出过长，已截断"提示）再回填模型历史，避免单次大输出（如误 `cat` 超大文件）长期占用对话上下文 token。

### 4.5.1 历史指标趋势工具（query_history）

用于回答"最近怎么样 / 是否变慢 / 磁盘还能撑多久"等趋势类问题，比单次快照更有诊断价值。

- **数据来源**：`host_metrics` 表，由监控面板轮询（`monitor_snapshot`）、agent 会话开始、AI 巡检三个采集点复用写入；同一主机 **60 秒内**已有记录时跳过写入（`insert_metric`），避免监控面板高频轮询把历史记录得过于密集；
- **保留期**：应用启动时清理 90 天前的记录（`prune_metrics`），`window_hours` 上限对齐为 2160 小时（90 天）；
- **`granularity`（分钟 / 小时 / 天）**：
  - `minute`：原始采样点，不聚合，适合看最近几小时的细节波动；
  - `hour`：按小时取均值再分析，适合看当天走势；
  - `day`：按天取均值再分析，适合看长周期趋势 / 容量规划（避免采样密度不均时线性回归被密集时段带偏）；
  - 未显式传入时按 `window_hours` 自动推断：≤6 小时 → minute，≤48 小时 → hour，否则 → day；
- **查询上限**：按窗口大小动态计算（覆盖 60 秒最小写入间隔下窗口内可能出现的全部行数，硬顶 20 万行防护内存），取窗口内**最新**的 N 条（`ORDER BY ts DESC LIMIT` 后反转），避免长窗口叠加密集采样时旧的固定上限会静默丢弃最新数据；
- **回填模型的文本**：聚合/降采样后固定在 30 个点左右外加统计摘要（斜率、外推预测），token 成本与原始采样密度、DB 查询上限无关。

### 4.6 审计日志（agent.rs + audit.rs）

每个工具调用结束时写一条 `audit_logs`：

- 时间戳、会话 ID、主机 id / 标签、工具名、操作来源（`source`：`agent` / `guard` / `mcp` / `remediation`）、命令摘要（截断 500 字符）；
- 安全级别、审批方式（`auto` / `approved` / `denied`）、执行状态（`executed` / `denied` / `error`）；
- 结果摘要（截断 300 字符）、耗时（ms）。

前端「操作审计」面板通过 `list_audit_logs` 拉取最近 1000 条，并提供「清空」入口（`clear_audit_logs`，二次确认后删除全部记录）。

---


## 6. AI 配置（ai.rs）

- 平台 CRUD：name / base_url / protocol（默认 `openai-compatible`）/ enabled / API Key；
- **多模型**：每个平台持有 `ai_models` 列表，保存时全量替换；`set_active_ai_model` 把目标模型置为唯一激活项（先全部置 0 再置 1）；每个模型可配置 `context_window`（默认 128k），作为发送视图的 token 预算与用量条分母，不按模型名猜测窗口；
- **测试连接**：非流式请求 `{base_url}/chat/completions`（`max_tokens: 1`），返回成功或带错误详情的提示（401 / 429 等）；
- 预置平台：DeepSeek、OpenAI、通义千问、Kimi、Ollama，各带两个默认模型，用户可自由增删改。

---

