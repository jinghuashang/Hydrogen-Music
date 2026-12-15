const { contextBridge, ipcRenderer } = require('electron')

function safeClone(obj) {
    if (!obj || typeof obj !== 'object') return obj
    try {
        return JSON.parse(JSON.stringify(obj))
    } catch (_) {
        return obj
    }
}
 
function windowMin() {
    ipcRenderer.send('window-min')
}
function windowMax() {
    ipcRenderer.send('window-max')
}
function windowClose() {
    ipcRenderer.send('window-close')
}
function toRegister(url) {
    ipcRenderer.send('to-register', url)
}
function beforeQuit(callback) {
    ipcRenderer.on('player-save', callback)
}
function exitApp(playlist) {
    ipcRenderer.send('exit-app', playlist)
}
function startDownload() {
    ipcRenderer.send('download-start')
}
function download(url) {
    ipcRenderer.send('download', url)
}
function downloadNext(callback) {
    ipcRenderer.on('download-next', callback)
}
function downloadProgress(callback) {
    ipcRenderer.on('download-progress', callback)
}
function downloadPause(close) {
    ipcRenderer.send('download-pause', close)
}
function downloadResume() {
    ipcRenderer.send('download-resume')
}
function downloadCancel() {
    ipcRenderer.send('download-cancel')
}
function lyricControl(callback) {
    ipcRenderer.on('lyric-control', callback)
}
function scanLocalMusic(type) {
    ipcRenderer.send('scan-local-music', type)
}
function localMusicFiles(callback) {
    ipcRenderer.on('local-music-files', callback)
}
function localMusicCount(callback) {
    ipcRenderer.on('local-music-count', callback)
}
function playOrPauseMusic(callback) {
    ipcRenderer.on('music-playing-control', callback)
}
function playOrPauseMusicCheck(playing) {
    ipcRenderer.send('music-playing-check', playing)
}
function lastOrNextMusic(callback) {
    ipcRenderer.on('music-song-control', callback)
}
function changeMusicPlaymode(callback) {
    ipcRenderer.on('music-playmode-control', callback)
}
function changeTrayMusicPlaymode(mode) {
    ipcRenderer.send('music-playmode-tray-change', mode)
}
function volumeUp(callback) {
    ipcRenderer.on('music-volume-up', callback)
}
function volumeDown(callback) {
    ipcRenderer.on('music-volume-down', callback)
}
function musicProcessControl(callback) {
    ipcRenderer.on('music-process-control', callback)
}
function hidePlayer(callback) {
    ipcRenderer.on('hide-player', callback)
}
function setSettings(settings) {
    ipcRenderer.send('set-settings', settings)
    return Promise.resolve()
}
function clearLocalMusicData(type) {
    ipcRenderer.send('clear-local-music-data', type)
}
function registerShortcuts() {
    ipcRenderer.send('register-shortcuts')
}
function unregisterShortcuts() {
    ipcRenderer.send('unregister-shortcuts')
}
function openLocalFolder(path) {
    ipcRenderer.send('open-local-folder', path)
}
function saveLastPlaylist(playlist) {
    ipcRenderer.send('save-last-playlist', playlist)
}
function downloadVideoProgress(callback) {
    ipcRenderer.on('download-video-progress', callback)
}
function cancelDownloadMusicVideo() {
    ipcRenderer.send('cancel-download-music-video')
}
function copyTxt(txt) {
    ipcRenderer.send('copy-txt', txt)
}
function checkUpdate(callback) {
    ipcRenderer.on('check-update', callback)
}
function downloadUpdateProgress(callback) {
    ipcRenderer.on('update-download-progress', callback)
}
function setWindowTile(title) {
    ipcRenderer.send('set-window-title', title)
}
function log(level, text) {
    ipcRenderer.send('renderer-log', level, text)
}
let ncmPort = 36530
try { ncmPort = ipcRenderer.sendSync('get-ncm-port') || 36530 } catch (_) {}

contextBridge.exposeInMainWorld('windowApi', {
    ncmPort,
    unblockSongUrl: (payload) => ipcRenderer.invoke('unblock-song-url', payload),
    windowMin,
    windowMax,
    windowClose,
    toRegister,
    beforeQuit,
    exitApp,
    startDownload,
    download,
    downloadNext,
    downloadProgress,
    downloadPause,
    downloadResume,
    downloadCancel,
    lyricControl,
    scanLocalMusic,
    localMusicFiles,
    localMusicCount,
    getLocalMusicImage: (filePath) => ipcRenderer.invoke('get-image-base64', filePath),
    playOrPauseMusic,
    playOrPauseMusicCheck,
    lastOrNextMusic,
    changeMusicPlaymode,
    changeTrayMusicPlaymode,
    volumeUp,
    volumeDown,
    musicProcessControl,
    hidePlayer,
    setSettings,
    getSettings: () => ipcRenderer.invoke('get-settings'),
    getSystemFonts: () => ipcRenderer.invoke('get-system-fonts'),
    getKugouLyric: (payload) => ipcRenderer.invoke('get-kugou-lyric', payload),
    platform: process.platform,
    /** 任务栏歌词：把当前歌词行推给主进程（禁用时主进程只缓存） */
    setTaskbarLyric: (payload) => ipcRenderer.send('taskbar-lyric:set', payload),
    openFile: () => ipcRenderer.invoke('dialog:openFile'),
    clearLocalMusicData,
    registerShortcuts,
    unregisterShortcuts,
    getLastPlaylist: () => ipcRenderer.invoke('get-last-playlist'),
    openLocalFolder,
    saveLastPlaylist,
    getRequestData: (request) => ipcRenderer.invoke('get-request-data', request),
    getBiliRequestData: (request) => ipcRenderer.invoke('get-bili-request-data', request),
    getBiliVideo: (request) => ipcRenderer.invoke('get-bili-video', request),
    downloadVideoProgress,
    cancelDownloadMusicVideo,
    musicVideoIsExists: (obj) => ipcRenderer.invoke('music-video-isexists', obj),
    clearUnusedVideo: (state) => ipcRenderer.invoke('clear-unused-video', state),
    deleteMusicVideo: (id) => ipcRenderer.invoke('delete-music-video', id),
    getLocalMusicLyric: (filePath) => ipcRenderer.invoke('get-local-music-lyric', filePath),
    getAppVersion: () => ipcRenderer.invoke('get-app-version'),
    copyTxt,
    selectFile: () => ipcRenderer.invoke('select-file'),
    checkUpdate,
    downloadUpdateProgress,
    downloadUpdate: (url) => ipcRenderer.invoke('download-update', url),
    cancelDownloadUpdate: () => ipcRenderer.send('cancel-download-update'),
    setWindowTile,
    log,
    getLogDir: () => ipcRenderer.invoke('get-log-dir'),
    openLogDir: () => ipcRenderer.send('open-log-dir'),
    getDesktopSources: () => ipcRenderer.invoke('get-desktop-sources'),
    manualCheckUpdate: () => ipcRenderer.invoke('manual-check-update'),
    openUpdateDownload: () => ipcRenderer.invoke('open-update-download'),
    startUpdateDownload: () => ipcRenderer.invoke('start-update-download'),
    installUpdate: () => ipcRenderer.invoke('install-update'),
    cancelAutoDownloadUpdate: () => ipcRenderer.send('cancel-auto-download-update'),
    getGithubMirrors: () => ipcRenderer.invoke('get-github-mirrors'),
    testMirrorLatency: (mirrorUrl) => ipcRenderer.invoke('test-mirror-latency', mirrorUrl),
    onAutoUpdateStatus: (callback) => ipcRenderer.on('auto-update-status', callback),
    biliFetch: async (url, options = {}) => {
        const headers = {
            'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
            'Referer': 'https://www.bilibili.com/',
            ...options.headers
        }
        const fetchUrl = new URL(url)
        if (options.params) {
            Object.entries(options.params).forEach(([k, v]) => fetchUrl.searchParams.append(k, v))
        }
        const res = await fetch(fetchUrl.toString(), { ...options, headers })
        return res.json()
    },
    // 桌面歌词
    getDesktopLyricState: () => ipcRenderer.invoke('desktop-lyric-get-state'),
    toggleDesktopLyric: () => ipcRenderer.send('desktop-lyric-toggle'),
    setDesktopLyricLock: (locked) => ipcRenderer.send('desktop-lyric-set-lock', locked),
    setDesktopLyricIgnoreMouse: (ignore, options) => ipcRenderer.send('desktop-lyric-set-ignore-mouse', ignore, options),
    closeDesktopLyric: () => ipcRenderer.send('desktop-lyric-close'),
    sendDesktopLyricData: (data) => ipcRenderer.send('desktop-lyric-data-sync', safeClone(data)),
    onDesktopLyricData: (cb) => ipcRenderer.on('desktop-lyric-render-data', (e, d) => cb(d)),
    updateDesktopLyricConfig: (cfg) => ipcRenderer.send('desktop-lyric-config-update', safeClone(cfg)),
    onDesktopLyricConfig: (cb) => ipcRenderer.on('desktop-lyric-apply-config', (e, c) => cb(c)),
    sendDesktopLyricAction: (action, payload) => ipcRenderer.send('desktop-lyric-action', action, safeClone(payload)),
    onDesktopLyricLockStatus: (cb) => ipcRenderer.on('desktop-lyric-lock-status', (e, s) => cb(s)),
    onDesktopLyricStateChange: (cb) => ipcRenderer.on('desktop-lyric-state-change', (e, s) => cb(s)),
    onDesktopLyricRequestSync: (cb) => ipcRenderer.on('desktop-lyric-request-sync', () => cb()),
    onDesktopLyricMainAction: (cb) => ipcRenderer.on('desktop-lyric-main-action', (e, action, payload) => cb(action, payload)),
})