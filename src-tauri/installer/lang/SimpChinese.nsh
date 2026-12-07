; buffTerm 安装向导的简体中文自定义文案
; 由 tauri.conf.json > bundle > windows > nsis > customLanguageFiles > SimpChinese 引入。
;
; 机制：languages 里的每个语言，Tauri 会先找 customLanguageFiles 有没有对应文件；
; 一旦提供，就不再 include 它自带的那份 languages/SimpChinese.nsh。
; 所以本文件必须把全部字符串补齐，少一个都会在 makensis 阶段直接报错。
; 升级 tauri-cli 后如果上游新增/改名了 LangString，请按编译错误提示补到这里，
; 参考上游原文：crates/tauri-bundler/src/bundle/windows/nsis/languages/English.nsh
;
; 编码：本文件不要带 UTF-8 BOM。Tauri 写出前会自己补一次 BOM，若仓库里已经带 BOM
; 就变成双 BOM，第二个 BOM 会被当成正文，makensis 在第一行报
; 「Invalid command: "?;"」（实测 NSIS 3.11）。
;
; 向导骨架文字（下一步 / 取消 / 安装 / 完成 / 目录选择等）来自 NSIS 自带的
; Contrib/Language files/SimpChinese.nsh，不在本文件管辖范围内。
; 产品名与版本用 NSIS 的 ${PRODUCTNAME} / ${VERSION} 展开，上游部分语言文件里
; 写的是 {{product_name}}，而语言文件不经过 handlebars 渲染，会原样显示。

LangString addOrReinstall ${LANG_SIMPCHINESE} "添加 / 重新安装组件"
LangString alreadyInstalled ${LANG_SIMPCHINESE} "已经安装"
LangString alreadyInstalledLong ${LANG_SIMPCHINESE} "系统已安装 ${PRODUCTNAME} ${VERSION}。请选择要执行的操作，然后点击「下一步」继续。"
LangString appRunning ${LANG_SIMPCHINESE} "${PRODUCTNAME} 正在运行，请先退出后再试。"
LangString appRunningOkKill ${LANG_SIMPCHINESE} "${PRODUCTNAME} 正在运行。$\n点击「确定」将其结束。"
LangString chooseMaintenanceOption ${LANG_SIMPCHINESE} "请选择要执行的维护操作。"
LangString choowHowToInstall ${LANG_SIMPCHINESE} "请选择 ${PRODUCTNAME} 的安装方式。"
LangString createDesktop ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString dontUninstall ${LANG_SIMPCHINESE} "不卸载"
LangString dontUninstallDowngrade ${LANG_SIMPCHINESE} "不卸载（本安装程序不允许在不卸载的情况下降级）"
LangString failedToKillApp ${LANG_SIMPCHINESE} "无法结束 ${PRODUCTNAME}，请先手动退出后再试。"
LangString installingWebview2 ${LANG_SIMPCHINESE} "正在安装 WebView2..."
LangString newerVersionInstalled ${LANG_SIMPCHINESE} "系统已安装更新版本的 ${PRODUCTNAME}，不建议再安装旧版本。如果确实要安装此版本，建议先卸载当前版本。请选择要执行的操作，然后点击「下一步」继续。"
LangString older ${LANG_SIMPCHINESE} "较旧"
LangString olderOrUnknownVersionInstalled ${LANG_SIMPCHINESE} "系统中已安装 ${PRODUCTNAME}（$R4版本）。建议先卸载当前版本再安装。请选择要执行的操作，然后点击「下一步」继续。"
LangString silentDowngrades ${LANG_SIMPCHINESE} "本安装程序已禁用降级操作，无法在静默模式下继续，请使用图形界面安装程序。$\n"
LangString unableToUninstall ${LANG_SIMPCHINESE} "无法卸载！"
LangString uninstallApp ${LANG_SIMPCHINESE} "卸载 ${PRODUCTNAME}"
LangString uninstallBeforeInstalling ${LANG_SIMPCHINESE} "安装前先卸载"
LangString unknown ${LANG_SIMPCHINESE} "未知"
LangString webview2AbortError ${LANG_SIMPCHINESE} "WebView2 安装失败，缺少它应用无法运行。请重新运行安装程序。"
LangString webview2DownloadError ${LANG_SIMPCHINESE} "错误：WebView2 下载失败 - $0"
LangString webview2DownloadSuccess ${LANG_SIMPCHINESE} "WebView2 引导程序下载完成"
LangString webview2Downloading ${LANG_SIMPCHINESE} "正在下载 WebView2 引导程序..."
LangString webview2InstallError ${LANG_SIMPCHINESE} "错误：WebView2 安装失败，退出码 $1"
LangString webview2InstallSuccess ${LANG_SIMPCHINESE} "WebView2 安装完成"
LangString deleteAppData ${LANG_SIMPCHINESE} "删除应用数据（主机、凭据与历史记录）"
