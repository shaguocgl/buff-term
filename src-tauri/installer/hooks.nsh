; buffTerm 安装向导文案定制
; 由 tauri.conf.json > bundle > windows > nsis > installerHooks 引入。
;
; 编码：本文件保存为 UTF-8 with BOM。Tauri 对 hooks 是原样 !include、不补 BOM，
; 所以 BOM 由我们自己维护。实测 NSIS 3.11 在 ACP 936 的机器上不带 BOM 也能正确
; 识别 UTF-8，但那是未承诺的自动探测，保留 BOM 才是 makensis 明确支持的写法。
; 对照：bundle > windows > nsis > customLanguageFiles 指向的文件必须**不带** BOM，
; 因为 Tauri 会再补一次，双 BOM 会让 makensis 在第一行报 Invalid command。
;
; 引入时机：内置 installer.nsi 在写 MUI 图片 / 图标 / 完成页定义之前就 include 本文件，
; 因此这里负责页面文案。以下定义由模板自己给出，不要在此重复定义：
; MUI_ICON、MUI_UNICON、MUI_HEADERIMAGE_BITMAP、MUI_WELCOMEFINISHPAGE_BITMAP、
; MUI_FINISHPAGE_NOAUTOCLOSE、MUI_FINISHPAGE_RUN、MUI_FINISHPAGE_SHOWREADME。

; ---------- 欢迎页 ----------
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 buffTerm"
!define MUI_WELCOMEPAGE_TEXT "buffTerm 是开源的 SSH 终端与 AI Agent 桌面工具：协议级 SSH / SFTP、危险命令拦截、资源监控，以及把服务器能力开放给外部 AI 的 MCP 服务。$\n$\n本向导会把 buffTerm 安装到当前用户的 %LOCALAPPDATA%\buffTerm，不需要管理员权限。$\n$\n点击「下一步」继续。"

; ---------- 中途退出确认 ----------
!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "确定要退出 buffTerm 安装向导吗？"

; ---------- 完成页 ----------
; 默认文案只说「安装完成」，这里补上首次使用指引与未签名的 SmartScreen 放行步骤，
; 免得用户装完打不开再去翻 README。
!define MUI_FINISHPAGE_TITLE "buffTerm 已安装完成"
!define MUI_FINISHPAGE_TEXT "在左侧添加主机后即可使用终端与 AI Agent；在「设置 - MCP 服务」里可以把 buffTerm 作为 MCP 服务器，接入 Codex、Claude Desktop 等工具。$\n$\n安装包未做代码签名：若 Windows 弹出 SmartScreen 提示，请选择「更多信息」→「仍要运行」。$\n$\n点击「完成」退出安装向导。"
!define MUI_FINISHPAGE_LINK "访问 buffTerm 官网与文档"
!define MUI_FINISHPAGE_LINK_LOCATION "https://buffterm.com"

; ---------- 卸载确认页 ----------
; 勾选框会删除 $APPDATA / $LOCALAPPDATA 下的 com.buffterm.agent，
; 里面是加密后的主机凭据、AI 配置与审计历史，删掉无法恢复，所以在这里写明后果。
!define MUI_UNCONFIRMPAGE_TEXT_TOP "buffTerm 将从以下目录卸载。$\n$\n主机、凭据与历史记录默认保留，下次安装可继续使用；勾选「删除应用数据」会一并清除本机保存的加密凭据，且无法恢复。"
