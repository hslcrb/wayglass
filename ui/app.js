// Wayglass desktop UI. Talks to the Rust side through Tauri v2 commands.

const tauri = window.__TAURI__ || {};
const invoke = tauri.core ? tauri.core.invoke : async () => {
    throw new Error("Tauri bridge unavailable");
};
const listen = tauri.event ? tauri.event.listen : async () => () => {};

const state = {
    savePath: "",
    archiveOpen: false,
    archivePath: "",
    pages: [],
    currentUrl: "",
    currentTs: "",
    replayBase: "",
    crawling: false,
};

const $ = (id) => document.getElementById(id);

document.addEventListener("DOMContentLoaded", () => {
    setupTabs();
    setupTheme();
    setupActions();
    void bootstrap();
});

function setupTabs() {
    document.querySelectorAll(".tab").forEach((tab) => {
        tab.addEventListener("click", () => {
            document.querySelectorAll(".tab").forEach((t) => t.classList.remove("active"));
            document.querySelectorAll(".pane").forEach((p) => p.classList.remove("active"));
            tab.classList.add("active");
            $("pane-" + tab.dataset.tab).classList.add("active");
        });
    });
}

function setupTheme() {
    const stored = localStorage.getItem("wayglass-theme");
    if (stored === "light") {
        document.body.classList.remove("dark-theme");
        document.body.classList.add("light-theme");
    }
    $("themeToggle").addEventListener("click", () => {
        const light = document.body.classList.toggle("light-theme");
        document.body.classList.toggle("dark-theme", !light);
        localStorage.setItem("wayglass-theme", light ? "light" : "dark");
    });
}

async function bootstrap() {
    $("footerNote").textContent = "wayglass 0.1.0";
    try {
        const doctor = await invoke("doctor");
        const meta = $("engineMeta");
        if (doctor && doctor.ok && doctor.java) {
            meta.textContent = "heritrix " + doctor.java.heritrix_version + " ready";
        } else {
            meta.textContent = "heritrix missing";
            setStatus("archive", "Heritrix or Java was not found. Replay still works; archiving needs the bundled tools.", "error");
        }
    } catch (err) {
        $("engineMeta").textContent = "toolchain unknown";
    }
    try {
        const dir = await invoke("default_save_dir");
        state.savePath = dir || "";
        $("savePath").value = state.savePath;
    } catch (err) {
        $("savePath").value = "choose a folder to save captures";
    }
    await listen("crawl://progress", (event) => onProgress(event.payload));
    await listen("crawl://log", (event) => appendLog(event.payload));
    await listen("crawl://done", (event) => onCrawlDone(event.payload));
    await listen("crawl://fail", (event) => onCrawlFail(event.payload));
}

function setupActions() {
    $("savePath").addEventListener("change", () => {
        state.savePath = $("savePath").value.trim();
    });

    $("changePathBtn").addEventListener("click", async () => {
        try {
            const picked = await pickPath(true);
            if (picked) {
                state.savePath = picked;
                $("savePath").value = picked;
            }
        } catch (err) {
            setStatus("archive", "Type the folder path in the field, the picker is unavailable: " + err, "error");
        }
    });

    $("archiveBtn").addEventListener("click", () => void startArchive());
    $("urlInput").addEventListener("keydown", (event) => {
        if (event.key === "Enter") void startArchive();
    });

    $("clearLogBtn").addEventListener("click", () => {
        $("logView").textContent = "";
    });

    $("openFolderBtn").addEventListener("click", async () => {
        if (!state.archivePath) return;
        try {
            await invoke("reveal_path", { path: state.archivePath });
        } catch (err) {
            setStatus("archive", "Cannot open the folder: " + err, "error");
        }
    });

    $("openInReplayBtn").addEventListener("click", async () => {
        if (!state.archivePath) return;
        await openArchive(state.archivePath);
        document.querySelector('.tab[data-tab="replay"]').click();
    });

    $("archivePath").addEventListener("change", () => {
        state.archivePath = $("archivePath").value.trim();
    });

    $("openArchiveBtn").addEventListener("click", async () => {
        let path = $("archivePath").value.trim();
        if (!path) {
            try {
                path = await pickPath(false) || "";
            } catch (err) {
                setStatus("replay", "Type the archive path in the field, the picker is unavailable: " + err, "error");
                return;
            }
        }
        if (path) {
            await openArchive(path);
        }
    });

    $("searchBtn").addEventListener("click", () => void search());
    $("searchInput").addEventListener("keydown", (event) => {
        if (event.key === "Enter") void search();
    });
    $("timelineSelect").addEventListener("change", () => {
        const value = $("timelineSelect").value;
        state.currentTs = value;
        void showSnapshot(state.currentUrl, value);
    });
    $("inspectBtn").addEventListener("click", () => void inspectCurrent());
    $("closeInspector").addEventListener("click", () => {
        $("inspector").style.display = "none";
    });
}

async function pickPath(directory) {
    if (!tauri.dialog || !tauri.dialog.open) {
        throw new Error("no native dialog in this build");
    }
    const options = directory
        ? { directory: true, multiple: false, title: "Choose a folder" }
        : { multiple: false, title: "Open a WACZ or WARC", filters: [{ name: "Web archive", extensions: ["wacz", "warc", "gz"] }] };
    const picked = await tauri.dialog.open(options);
    if (!picked) return "";
    return Array.isArray(picked) ? picked[0] : picked;
}

function setStatus(where, text, kind) {
    const target = where === "archive" ? $("statusMsg") : $("replayStatus");
    target.textContent = text;
    target.classList.remove("error", "success");
    if (kind) target.classList.add(kind);
}

function appendLog(line) {
    const view = $("logView");
    if (!line) return;
    view.textContent += line + "\n";
    const lines = view.textContent.split("\n");
    if (lines.length > 500) view.textContent = lines.slice(-500).join("\n");
    view.scrollTop = view.scrollHeight;
}

function onProgress(progress) {
    $("progressArea").classList.add("active");
    const percent = Math.max(0, Math.min(100, progress.percent || 0));
    $("barFill").style.width = percent.toFixed(1) + "%";
    $("progPercent").textContent = percent.toFixed(0) + "%";
    const parts = [progress.phase];
    if (progress.downloaded !== undefined) {
        parts.push(progress.downloaded + " pages");
    }
    if (progress.queued) parts.push(progress.queued + " queued");
    if (progress.discovered) parts.push(progress.discovered + " found");
    if (progress.failures) parts.push(progress.failures + " failed");
    $("progDetail").textContent = parts.join(" · ");
    if (progress.phase === "crawling") {
        setStatus("archive", "Capturing with Heritrix…", null);
    } else if (progress.phase === "packaging") {
        setStatus("archive", "Packaging the WACZ…", null);
    }
}

async function startArchive() {
    if (state.crawling) return;
    const url = $("urlInput").value.trim();
    if (!url) {
        setStatus("archive", "Enter a URL to capture.", "error");
        return;
    }
    if (!state.savePath) {
        setStatus("archive", "Choose a save folder first.", "error");
        return;
    }
    const fileName = ($("fileNameInput").value || "capture.wacz").trim();
    const safeName = fileName.endsWith(".wacz") ? fileName : fileName + ".wacz";
    const out = state.savePath.replace(/[\\/]+$/, "") + "/" + safeName;
    const depth = parseInt($("depthSelect").value, 10) || 0;
    const maxUrls = parseInt($("maxUrlsInput").value, 10) || 200;
    const button = $("archiveBtn");
    button.classList.add("loading");
    button.disabled = true;
    state.crawling = true;
    $("actionButtons").style.display = "none";
    $("progressArea").classList.add("active");
    $("barFill").style.width = "0%";
    $("progPercent").textContent = "0%";
    $("progDetail").textContent = "starting heritrix…";
    $("logView").textContent = "";
    setStatus("archive", "Starting Heritrix…", null);
    try {
        await invoke("start_crawl", {
            url,
            out,
            depth: Math.max(depth, 0),
            maxUrls,
            workDir: state.savePath,
        });
    } catch (err) {
        state.crawling = false;
        button.classList.remove("loading");
        button.disabled = false;
        setStatus("archive", "Could not start: " + err, "error");
    }
}

function onCrawlDone(result) {
    state.crawling = false;
    const button = $("archiveBtn");
    button.classList.remove("loading");
    button.disabled = false;
    state.archivePath = result.output;
    $("barFill").style.width = "100%";
    $("progPercent").textContent = "100%";
    $("progDetail").textContent = result.pretty_bytes + " · " + result.pages + " pages";
    setStatus("archive", "Saved " + result.output + " (" + result.pretty_bytes + ")", "success");
    $("actionButtons").style.display = "flex";
}

function onCrawlFail(message) {
    state.crawling = false;
    const button = $("archiveBtn");
    button.classList.remove("loading");
    button.disabled = false;
    $("progDetail").textContent = "stopped";
    setStatus("archive", message || "The crawl failed.", "error");
    appendLog(message || "");
}

async function openArchive(path) {
    setStatus("replay", "Opening " + path + "…", null);
    try {
        const result = await invoke("open_archive", { path });
        state.archiveOpen = true;
        state.archivePath = path;
        state.pages = result.pages || [];
        state.replayBase = result.replay_base || "";
        $("archivePath").value = path;
        const info = result.info || {};
        setStatus("replay", (info.title || "archive") + " · " + info.snapshots + " captures · " + info.pretty_size, "null");
        renderUrls(state.pages.map((page) => ({
            url: page.url,
            title: page.title,
            snapshots: 1,
            last: page.timestamp,
            mime: "text/html",
        })));
        $("captureCount").textContent = (state.pages || []).length + " pages";
        if (state.pages.length > 0) {
            const first = state.pages[0];
            await selectUrl(first.url, first.timestamp);
        }
    } catch (err) {
        setStatus("replay", "Cannot open this archive: " + err, "error");
    }
}

async function search() {
    if (!state.archiveOpen) {
        setStatus("replay", "Open an archive first.", "error");
        return;
    }
    const query = $("searchInput").value.trim();
    try {
        const rows = await invoke("search_urls", { query, limit: 300 });
        renderUrls(rows || []);
        $("captureCount").textContent = (rows || []).length + " urls";
    } catch (err) {
        setStatus("replay", "Search failed: " + err, "error");
    }
}

function renderUrls(rows) {
    const list = $("urlList");
    list.textContent = "";
    if (!rows || rows.length === 0) {
        const empty = document.createElement("div");
        empty.className = "empty";
        empty.textContent = "nothing here yet";
        list.appendChild(empty);
        return;
    }
    rows.forEach((row) => {
        const item = document.createElement("div");
        item.className = "url-item";
        if (row.url === state.currentUrl) item.classList.add("active");
        const title = document.createElement("span");
        title.className = "title";
        title.textContent = row.title || row.url;
        const url = document.createElement("span");
        url.className = "url";
        url.textContent = row.url;
        item.appendChild(title);
        item.appendChild(url);
        item.addEventListener("click", () => {
            document.querySelectorAll(".url-item").forEach((el) => el.classList.remove("active"));
            item.classList.add("active");
            const ts = row.last || row.timestamp || "";
            void selectUrl(row.url, ts);
        });
        list.appendChild(item);
    });
}

async function selectUrl(url, timestamp) {
    state.currentUrl = url;
    $("viewerUrl").textContent = url;
    try {
        const snapshots = await invoke("snapshots", { url });
        const select = $("timelineSelect");
        select.textContent = "";
        (snapshots || []).forEach((snapshot) => {
            const option = document.createElement("option");
            option.value = snapshot.timestamp;
            const time = snapshot.timestamp || "";
            const pretty = time.length === 14
                ? time.slice(0, 4) + "-" + time.slice(4, 6) + "-" + time.slice(6, 8) + " " + time.slice(8, 10) + ":" + time.slice(10, 12) + ":" + time.slice(12, 14)
                : time;
            option.textContent = pretty + " · " + snapshot.status + " · " + (snapshot.mime || "?");
            select.appendChild(option);
        });
        const chosen = timestamp || (snapshots && snapshots.length ? snapshots[snapshots.length - 1].timestamp : "");
        if (chosen) {
            select.value = chosen;
        }
        await showSnapshot(url, chosen || "");
    } catch (err) {
        setStatus("replay", "Cannot read that capture: " + err, "error");
    }
}

async function showSnapshot(url, timestamp) {
    if (!url) return;
    state.currentTs = timestamp || "";
    $("viewerUrl").textContent = url;
    try {
        const target = await invoke("replay_url", { url, timestamp: timestamp || null });
        $("replayFrame").src = target;
    } catch (err) {
        setStatus("replay", "Replay failed: " + err, "error");
    }
}

async function inspectCurrent() {
    if (!state.currentUrl) return;
    try {
        const record = await invoke("inspect_record", { url: state.currentUrl, timestamp: state.currentTs || null });
        const body = $("inspectorBody");
        body.textContent = "";
        const lines = [
            "url        " + record.url,
            "timestamp  " + record.timestamp,
            "status     " + record.status + " " + (record.reason || ""),
            "mime       " + record.mime,
            "bytes      " + record.size,
            "digest     " + (record.digest || "-"),
            "record     " + record.record_digest,
            "payload    " + record.payload_sha256,
            "warc       " + record.warc + " @" + record.offset,
            "",
            "headers",
        ];
        (record.headers || []).forEach((header) => {
            lines.push("  " + header.name + ": " + header.value);
        });
        body.textContent = lines.join("\n");
        $("inspector").style.display = "block";
    } catch (err) {
        setStatus("replay", "Inspector failed: " + err, "error");
    }
}
