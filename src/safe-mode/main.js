// v0.4.1 S-2：安全模式（救援模式）静态页逻辑。
// 不加载 Vue、不启动 DSH、不发网络请求；只用 Tauri IPC 读诊断 / 写修复意图。
import "./safe-mode.css";
import { commands } from "../api/bindings.ts";
import { call } from "../api/client.js";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

const STRINGS = {
  "zh-CN": {
    title: "DSH 版本管理器 · 安全模式",
    subtitle: "主界面无法正常启动时的兜底入口。可诊断、可备份、可重置，不会静默删除数据。",
    reason: "进入原因",
    configBroken: "检测到 config.json 损坏：已把原文件重命名保留，并回退默认配置。请导出诊断后再决定是否重置。",
    env: "环境信息",
    exe: "程序",
    root: "数据根",
    logs: "日志目录",
    versions: "已安装版本",
    instances: "实例数",
    os: "系统",
    disk: "磁盘剩余",
    webview2: "WebView2",
    webview2Ok: "已安装",
    webview2Missing: "缺失",
    failures: "连续失败",
    recent: "最近错误（app.log 尾部，已脱敏）",
    noErrors: "（没有错误记录）",
    repair: "修复动作",
    export: "导出诊断包",
    resetConfig: "重置配置",
    resetWebview: "重置 WebView2 数据",
    initWorkspace: "初始化工作环境",
    continue: "继续正常启动",
    close: "关闭",
    openLogs: "打开日志目录",
    openBackup: "打开备份目录",
    confirmTitle: "确认操作",
    confirmRun: "确认执行",
    cancel: "取消",
    restartHint: "已记录，重启后生效。程序即将退出，请重新打开。",
    reinstallTitle: "最后手段：重新下载并部署",
    reinstall: "若以上修复都无效，请重新下载并部署（不会自动删除 exe 或数据）：\n1) 退出本程序；\n2) 从下载页获取最新的 dsh-multiver.exe（Windows 便携版，单文件）；\n3) 把 exe 放到普通可写目录（桌面 / 下载 / 用户目录），不要放 DSH workspace、C:\\Program Files 或只读目录；\n4) 用它覆盖旧 exe；数据根与配置可保留，想彻底重来再考虑上面的「初始化工作环境」；\n5) 若仍打不开，先修复或重装 Microsoft Edge WebView2 运行时，再启动；\n6) 仍失败：用「导出诊断包」并附上日志反馈。",
    downloadProgram: "下载最新版 dsh-multiver",
    downloadWebview: "修复 / 下载 WebView2",
    downloadHint: "下载地址（复制到浏览器也可打开）：",
    mainRecovered: "主界面已恢复，可直接关闭本窗口。",
    failed: "操作失败",
    confirmResetConfig: "将把 config.json（含 .broken-*）备份到 backup/，然后写回默认配置。已安装版本与 homes/ 原地保留，但版本列表需要重新指定原数据根才能看到。",
    confirmResetWebview: "将把主界面与内嵌窗口的 WebView2 数据移入 trash/safe-reset-<时间戳>/。会重置主题 / 语言等界面偏好，不碰 DSH 会话与凭据。",
    confirmInit: "将把 versions / home / homes / store / cache / state / webview / logs / config.json 移入 trash/safe-reset-<时间戳>/ 并重建默认目录。已安装版本需要重装，实例与共享 home 里的会话和凭据在 trash 中可手工找回。此操作不可自动撤销。",
    seconds: "秒",
  },
  "zh-TW": {
    title: "DSH 版本管理器 · 安全模式",
    subtitle: "主介面無法正常啟動時的備援入口。可診斷、可備份、可重設，不會靜默刪除資料。",
    reason: "進入原因",
    configBroken: "偵測到 config.json 損壞：已將原檔重新命名保留，並回退預設設定。請先匯出診斷再決定是否重設。",
    env: "環境資訊",
    exe: "程式",
    root: "資料根",
    logs: "日誌目錄",
    versions: "已安裝版本",
    instances: "執行個體數",
    os: "系統",
    disk: "磁碟剩餘",
    webview2: "WebView2",
    webview2Ok: "已安裝",
    webview2Missing: "缺少",
    failures: "連續失敗",
    recent: "最近錯誤（app.log 尾部，已脫敏）",
    noErrors: "（沒有錯誤紀錄）",
    repair: "修復動作",
    export: "匯出診斷包",
    resetConfig: "重設設定",
    resetWebview: "重設 WebView2 資料",
    initWorkspace: "初始化工作環境",
    continue: "繼續正常啟動",
    close: "關閉",
    openLogs: "開啟日誌目錄",
    openBackup: "開啟備份目錄",
    confirmTitle: "確認操作",
    confirmRun: "確認執行",
    cancel: "取消",
    restartHint: "已記錄，重新啟動後生效。程式即將結束，請重新開啟。",
    reinstallTitle: "最後手段：重新下載並部署",
    reinstall: "若以上修復都無效，請依下列步驟重裝（不會自動刪除 exe 或資料）：\n1) 結束本程式；\n2) 從下載頁取得最新的 dsh-multiver.exe（Windows 可攜版，單一檔案）；\n3) 把 exe 放到一般可寫目錄（桌面 / 下載 / 使用者目錄），不要放在 DSH workspace、C:\\Program Files 或唯讀目錄；\n4) 用它覆蓋舊 exe；資料根與設定可保留，想徹底重來再考慮上面的「初始化工作環境」；\n5) 若仍無法開啟，先修復或重裝 Microsoft Edge WebView2 執行階段，再啟動；\n6) 仍失敗：用「匯出診斷包」並附上日誌回報。",
    downloadProgram: "下載最新版 dsh-multiver",
    downloadWebview: "修復 / 下載 WebView2",
    downloadHint: "下載位址（複製到瀏覽器也可開啟）：",
    mainRecovered: "主介面已恢復，可直接關閉本視窗。",
    failed: "操作失敗",
    confirmResetConfig: "將把 config.json（含 .broken-*）備份到 backup/，然後寫回預設設定。已安裝版本與 homes/ 原地保留，但版本清單需要重新指定原資料根才能看到。",
    confirmResetWebview: "將把主介面與內嵌視窗的 WebView2 資料移入 trash/safe-reset-<時間戳>/。會重設主題 / 語言等介面偏好，不碰 DSH 工作階段與憑證。",
    confirmInit: "將把 versions / home / homes / store / cache / state / webview / logs / config.json 移入 trash/safe-reset-<時間戳>/ 並重建預設目錄。已安裝版本需要重裝，執行個體與共享 home 裡的工作階段和憑證可在 trash 中手動找回。此操作無法自動復原。",
    seconds: "秒",
  },
  en: {
    title: "DSH Version Manager · Safe Mode",
    subtitle: "Fallback entry point when the main UI cannot start. Diagnose, back up, reset — never silently delete data.",
    reason: "Reason",
    configBroken: "config.json is corrupted: the original file was renamed and kept, and defaults were restored. Export diagnostics before deciding whether to reset.",
    env: "Environment",
    exe: "Program",
    root: "Data root",
    logs: "Logs",
    versions: "Installed versions",
    instances: "Instances",
    os: "System",
    disk: "Disk free",
    webview2: "WebView2",
    webview2Ok: "installed",
    webview2Missing: "missing",
    failures: "Consecutive failures",
    recent: "Recent errors (tail of app.log, redacted)",
    noErrors: "(no error records)",
    repair: "Repair actions",
    export: "Export diagnostics",
    resetConfig: "Reset config",
    resetWebview: "Reset WebView2 data",
    initWorkspace: "Initialize workspace",
    continue: "Continue normal startup",
    close: "Close",
    openLogs: "Open logs folder",
    openBackup: "Open backup folder",
    confirmTitle: "Confirm",
    confirmRun: "Confirm",
    cancel: "Cancel",
    restartHint: "Recorded. It takes effect after restart; the app will exit now — open it again.",
    reinstallTitle: "Last resort: download and deploy again",
    reinstall: "If none of the repairs work, reinstall as follows (the exe and your data are never deleted automatically):\n1) Exit this app.\n2) Get the latest dsh-multiver.exe from the download page (Windows portable, single file).\n3) Put the exe in a normal writable folder (Desktop, Downloads, any user folder) — not a DSH workspace, C:\\Program Files, or a read-only folder.\n4) Replace the old exe with it. Keep the data root and config unless you want a full reset via Initialize workspace above.\n5) If it still will not open, repair or reinstall the Microsoft Edge WebView2 Runtime, then start again.\n6) Still failing: use Export diagnostics and attach the logs.",
    downloadProgram: "Download latest dsh-multiver",
    downloadWebview: "Repair / download WebView2",
    downloadHint: "Download URL (also openable by copying into a browser):",
    mainRecovered: "The main UI has recovered — you can close this window.",
    failed: "Action failed",
    confirmResetConfig: "config.json (including .broken-*) will be backed up to backup/ and defaults written back. Installed versions and homes/ stay in place, but the version list needs the original data root selected again.",
    confirmResetWebview: "WebView2 data of the main window and embedded windows will be moved to trash/safe-reset-<timestamp>/. UI preferences (theme/language) reset; DSH sessions and credentials are untouched.",
    confirmInit: "versions / home / homes / store / cache / state / webview / logs / config.json will be moved to trash/safe-reset-<timestamp>/ and default folders recreated. Installed versions must be reinstalled; sessions and credentials in instances and the shared home can be recovered from trash manually. This cannot be undone automatically.",
    seconds: "s",
  },
  ja: {
    title: "DSH バージョンマネージャー · セーフモード",
    subtitle: "メイン画面が起動できないときの復旧入口です。診断・バックアップ・リセットができ、データを無言で削除しません。",
    reason: "開始理由",
    configBroken: "config.json の破損を検出しました。元ファイルは名前を変えて保存し、既定の設定に戻しました。リセットする前に診断を書き出してください。",
    env: "環境情報",
    exe: "プログラム",
    root: "データルート",
    logs: "ログ",
    versions: "インストール済みバージョン",
    instances: "インスタンス数",
    os: "システム",
    disk: "空き容量",
    webview2: "WebView2",
    webview2Ok: "インストール済み",
    webview2Missing: "未インストール",
    failures: "連続失敗",
    recent: "最近のエラー（app.log 末尾・マスク済み）",
    noErrors: "（エラー記録なし）",
    repair: "修復操作",
    export: "診断パッケージを書き出す",
    resetConfig: "設定をリセット",
    resetWebview: "WebView2 データをリセット",
    initWorkspace: "作業環境を初期化",
    continue: "通常起動を続ける",
    close: "閉じる",
    openLogs: "ログフォルダーを開く",
    openBackup: "バックアップを開く",
    confirmTitle: "確認",
    confirmRun: "実行する",
    cancel: "キャンセル",
    restartHint: "記録しました。再起動後に反映されます。まもなく終了するので、もう一度起動してください。",
    reinstallTitle: "最終手段：再ダウンロードと再配置",
    reinstall: "修復しても直らない場合は、次の手順で再インストールしてください（exe とデータは自動削除されません）：\n1) 本アプリを終了する。\n2) ダウンロードページから最新の dsh-multiver.exe（Windows ポータブル版・単一ファイル）を取得する。\n3) exe を通常の書き込み可能なフォルダー（デスクトップ / ダウンロード / ユーザーフォルダー）に置く。DSH workspace、C:\\Program Files、読み取り専用フォルダーには置かない。\n4) 古い exe を置き換える。データルートと設定は残してよい（完全にやり直す場合のみ上の「作業環境を初期化」）。\n5) それでも開けない場合は Microsoft Edge WebView2 ランタイムを修復または再インストールしてから起動する。\n6) それでも失敗する場合は「診断パッケージを書き出す」でログを添えて報告してください。",
    downloadProgram: "最新版 dsh-multiver をダウンロード",
    downloadWebview: "WebView2 の修復 / ダウンロード",
    downloadHint: "ダウンロード URL（ブラウザーに貼り付けても開けます）：",
    mainRecovered: "メイン画面が復旧しました。このウィンドウを閉じて構いません。",
    failed: "操作に失敗しました",
    confirmResetConfig: "config.json（.broken-* を含む）を backup/ にバックアップし、既定の設定を書き戻します。インストール済みバージョンと homes/ は残りますが、バージョン一覧には元のデータルートを再指定する必要があります。",
    confirmResetWebview: "メイン画面と埋め込みウィンドウの WebView2 データを trash/safe-reset-<タイムスタンプ>/ に移動します。テーマや言語などの画面設定は初期化され、DSH のセッションと認証情報は対象外です。",
    confirmInit: "versions / home / homes / store / cache / state / webview / logs / config.json を trash/safe-reset-<タイムスタンプ>/ に移動し、既定のフォルダーを作り直します。インストール済みバージョンは再インストールが必要で、インスタンスと共有 home のセッション・認証情報は trash から手動で復元できます。自動では元に戻せません。",
    seconds: "秒",
  },
  ko: {
    title: "DSH 버전 관리자 · 안전 모드",
    subtitle: "기본 화면이 시작되지 않을 때의 복구 진입점입니다. 진단·백업·초기화가 가능하며 데이터를 조용히 삭제하지 않습니다.",
    reason: "진입 이유",
    configBroken: "config.json 손상을 감지했습니다. 원본 파일은 이름을 바꿔 보관하고 기본 설정으로 되돌렸습니다. 초기화 전에 진단 패키지를 내보내세요.",
    env: "환경 정보",
    exe: "프로그램",
    root: "데이터 루트",
    logs: "로그",
    versions: "설치된 버전",
    instances: "인스턴스 수",
    os: "시스템",
    disk: "남은 공간",
    webview2: "WebView2",
    webview2Ok: "설치됨",
    webview2Missing: "없음",
    failures: "연속 실패",
    recent: "최근 오류(app.log 끝부분, 마스킹됨)",
    noErrors: "(오류 기록 없음)",
    repair: "복구 작업",
    export: "진단 패키지 내보내기",
    resetConfig: "설정 초기화",
    resetWebview: "WebView2 데이터 초기화",
    initWorkspace: "작업 환경 초기화",
    continue: "정상 시작 계속",
    close: "닫기",
    openLogs: "로그 폴더 열기",
    openBackup: "백업 폴더 열기",
    confirmTitle: "확인",
    confirmRun: "실행",
    cancel: "취소",
    restartHint: "기록했습니다. 다시 시작하면 적용됩니다. 곧 종료되니 다시 실행해 주세요.",
    reinstallTitle: "최후 수단: 다시 내려받아 배포",
    reinstall: "복구가 모두 실패하면 다음 순서로 재설치하세요(exe와 데이터는 자동으로 삭제되지 않습니다):\n1) 이 앱을 종료합니다.\n2) 다운로드 페이지에서 최신 dsh-multiver.exe(Windows 포터블, 단일 파일)를 받습니다.\n3) exe를 일반 쓰기 가능 폴더(바탕 화면 / 다운로드 / 사용자 폴더)에 둡니다. DSH workspace, C:\\Program Files, 읽기 전용 폴더에는 두지 마세요.\n4) 기존 exe를 교체합니다. 데이터 루트와 설정은 유지해도 됩니다(완전히 새로 시작하려면 위의 「작업 환경 초기화」).\n5) 그래도 열리지 않으면 Microsoft Edge WebView2 런타임을 복구하거나 재설치한 뒤 시작하세요.\n6) 계속 실패하면 「진단 패키지 내보내기」로 로그를 첨부해 알려주세요.",
    downloadProgram: "최신 dsh-multiver 다운로드",
    downloadWebview: "WebView2 복구 / 다운로드",
    downloadHint: "다운로드 주소(브라우저에 붙여 넣어도 열립니다):",
    mainRecovered: "기본 화면이 복구되었습니다. 이 창을 닫아도 됩니다.",
    failed: "작업 실패",
    confirmResetConfig: "config.json(.broken-* 포함)을 backup/에 백업한 뒤 기본 설정을 기록합니다. 설치된 버전과 homes/는 그대로 남지만, 버전 목록을 보려면 원래 데이터 루트를 다시 지정해야 합니다.",
    confirmResetWebview: "기본 창과 내장 창의 WebView2 데이터를 trash/safe-reset-<타임스탬프>/로 옮깁니다. 테마·언어 등 화면 설정은 초기화되며 DSH 세션과 자격 증명은 건드리지 않습니다.",
    confirmInit: "versions / home / homes / store / cache / state / webview / logs / config.json을 trash/safe-reset-<타임스탬프>/로 옮기고 기본 폴더를 다시 만듭니다. 설치된 버전은 재설치해야 하며, 인스턴스와 공유 home의 세션·자격 증명은 trash에서 직접 복구할 수 있습니다. 자동으로 되돌릴 수 없습니다.",
    seconds: "초",
  },
};

function pickLang() {
  const raw = (navigator.language || "en").toLowerCase();
  if (raw.startsWith("zh-tw") || raw.startsWith("zh-hk") || raw.startsWith("zh-hant")) return "zh-TW";
  if (raw.startsWith("zh")) return "zh-CN";
  if (raw.startsWith("ja")) return "ja";
  if (raw.startsWith("ko")) return "ko";
  return "en";
}

const LANG = pickLang();
const T = STRINGS[LANG];
document.documentElement.lang = LANG;

// 兜底：修复都无效时，用户需要明确的下载入口与部署步骤（不依赖任何网络请求，只打开系统浏览器）。
const DOWNLOAD_URL = "https://github.com/K1-lihongrong/dsh-multiver/releases";
const WEBVIEW2_URL = "https://developer.microsoft.com/microsoft-edge/webview2/";

const root = document.getElementById("safe-root");

root.innerHTML = `
  <header>
    <h1>${T.title}<span class="badge">SAFE MODE</span></h1>
    <div class="muted" style="margin-top:4px">${T.subtitle}</div>
  </header>

  <div id="recovered" class="banner ok" hidden>${T.mainRecovered}</div>
  <div id="reason-banner" class="banner warn">
    <strong>${T.reason}：</strong><span id="reason"></span>
    <div id="config-broken" class="muted" hidden style="margin-top:6px">${T.configBroken}</div>
  </div>

  <h2>${T.env}</h2>
  <div class="grid" id="env-grid"></div>

  <h2>${T.recent}</h2>
  <pre id="recent"></pre>

  <h2>${T.repair}</h2>
  <div class="actions">
    <button id="btn-export" class="primary">${T.export}</button>
    <button id="btn-open-logs">${T.openLogs}</button>
    <button id="btn-open-backup">${T.openBackup}</button>
  </div>
  <div class="result" id="result" hidden></div>
  <div class="actions">
    <button id="btn-reset-config" class="danger">${T.resetConfig}</button>
    <button id="btn-reset-webview" class="danger">${T.resetWebview}</button>
    <button id="btn-init" class="danger">${T.initWorkspace}</button>
  </div>

  <h2>${T.reinstallTitle}</h2>
  <div class="reinstall">${T.reinstall}</div>
  <div class="actions">
    <button id="btn-download-program" class="primary">${T.downloadProgram}</button>
    <button id="btn-download-webview">${T.downloadWebview}</button>
  </div>
  <div class="urls">
    <div><span class="muted">${T.downloadHint}</span><code>${DOWNLOAD_URL}</code></div>
    <div><code>${WEBVIEW2_URL}</code></div>
  </div>

  <div class="actions" style="margin-top:20px">
    <button id="btn-continue" class="primary">${T.continue}</button>
    <button id="btn-close">${T.close}</button>
  </div>

  <div class="overlay" id="overlay" hidden>
    <div class="dialog">
      <h3>${T.confirmTitle}</h3>
      <p id="confirm-text"></p>
      <div class="actions">
        <button id="confirm-cancel">${T.cancel}</button>
        <button id="confirm-run" class="danger">${T.confirmRun}</button>
      </div>
    </div>
  </div>
`;

const $ = (id) => document.getElementById(id);
let pendingAction = null;

function showResult(text, isError = false) {
  const el = $("result");
  el.hidden = false;
  el.textContent = text;
  el.style.color = isError ? "var(--danger)" : "var(--text-2)";
}

function ask(message, fn) {
  $("confirm-text").textContent = message;
  pendingAction = fn;
  $("overlay").hidden = false;
}

$("confirm-cancel").addEventListener("click", () => {
  pendingAction = null;
  $("overlay").hidden = true;
});
$("confirm-run").addEventListener("click", async () => {
  const fn = pendingAction;
  pendingAction = null;
  $("overlay").hidden = true;
  if (fn) await fn();
});

function diskText(mb) {
  if (mb == null) return "—";
  if (mb >= 1024) return (mb / 1024).toFixed(1) + " GB";
  return mb + " MB";
}

function fillEnv(info) {
  const d = info.diag;
  const rows = [
    [T.exe, d.exe],
    [T.root, d.root],
    [T.logs, d.logs_dir],
    [T.versions, d.versions.length ? d.versions.join(", ") : "—"],
    [T.instances, String(d.instance_count)],
    [T.os, d.env.windows || d.env.os + " / " + d.env.arch],
    [T.disk, diskText(d.env.disk_free_mb)],
    [T.webview2, d.env.webview2 ? T.webview2Ok : T.webview2Missing],
    [T.failures, d.startup_failures + (d.clean_exit ? "" : " · " + T.reason)],
  ];
  const grid = $("env-grid");
  grid.innerHTML = "";
  for (const [k, v] of rows) {
    const kEl = document.createElement("div");
    kEl.className = "k";
    kEl.textContent = k;
    const vEl = document.createElement("div");
    vEl.className = "v";
    vEl.textContent = v;
    grid.append(kEl, vEl);
  }
  $("recent").textContent = d.recent_errors.trim() || T.noErrors;
}

async function load() {
  try {
    const info = await call(commands.safe_mode_info());
    $("reason").textContent = info.reason || "—";
    $("config-broken").hidden = !info.config_broken;
    fillEnv(info);
  } catch (e) {
    $("reason").textContent = String(e);
  }
}

async function repair(action, confirmText) {
  ask(confirmText, async () => {
    try {
      const msg = await call(commands.safe_mode_repair(action));
      showResult(msg + "\n\n" + T.restartHint);
      setTimeout(() => call(commands.exit_app()).catch(() => {}), 1500);
    } catch (e) {
      showResult(T.failed + "：" + e, true);
    }
  });
}

$("btn-export").addEventListener("click", async () => {
  $("btn-export").disabled = true;
  try {
    const path = await call(commands.safe_mode_export());
    showResult("✓ " + path);
  } catch (e) {
    showResult(T.failed + "：" + e, true);
  } finally {
    $("btn-export").disabled = false;
  }
});

$("btn-open-logs").addEventListener("click", () => {
  call(commands.safe_mode_open_path("logs")).catch((e) => showResult(T.failed + "：" + e, true));
});
$("btn-open-backup").addEventListener("click", () => {
  call(commands.safe_mode_open_path("backup")).catch((e) => showResult(T.failed + "：" + e, true));
});
$("btn-reset-config").addEventListener("click", () => repair("reset_config", T.confirmResetConfig));
$("btn-reset-webview").addEventListener("click", () => repair("reset_webview", T.confirmResetWebview));
$("btn-init").addEventListener("click", () => repair("init_workspace", T.confirmInit));

$("btn-continue").addEventListener("click", async () => {
  $("btn-continue").disabled = true;
  try {
    const msg = await call(commands.safe_mode_continue());
    showResult(msg);
  } catch (e) {
    $("btn-continue").disabled = false;
    showResult(T.failed + "：" + e, true);
  }
});

function openExternal(url) {
  call(commands.open_url(url)).catch((e) => showResult(T.failed + "：" + e, true));
}
$("btn-download-program").addEventListener("click", () => openExternal(DOWNLOAD_URL));
$("btn-download-webview").addEventListener("click", () => openExternal(WEBVIEW2_URL));

$("btn-close").addEventListener("click", () => {
  getCurrentWindow().close().catch((e) => showResult(T.failed + "：" + e, true));
});

listen("safe-mode:main-recovered", () => {
  $("recovered").hidden = false;
}).catch(() => {});

load();
