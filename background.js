const logger = require('./src/electron/logger')
// 日志落盘需最先初始化：捕获后续模块加载阶段（UNM/NCM API）的输出
logger.init()
const startNeteaseMusicApi = require('./src/electron/services')
const IpcMainEvent = require('./src/electron/ipcMain')
const MusicDownload = require('./src/electron/download')
const LocalFiles = require('./src/electron/localmusic')
const InitTray = require('./src/electron/tray')
const registerShortcuts = require('./src/electron/shortcuts')
const { applyTaskbarLyric, setTaskbarStyle, styleFromSettings } = require('./src/electron/taskbarLyric')
const DesktopLyric = require('./src/desktopLyric/desktopLyricManager')
const {
    checkUpdate,
    normalizeUpdateSource,
} = require('./src/electron/updateChecker')

const { app, BrowserWindow, globalShortcut, shell, session } = require('electron')
const fs = require('fs')
const Winstate = require('electron-win-state').default
const path = require('path')
const Store = require('electron-store');
const settingsStore = new Store({name: 'settings'});

// 仅开发环境放宽 TLS 校验便于调试，打包后保持证书校验
if (!app.isPackaged) process.env.NODE_TLS_REJECT_UNAUTHORIZED = '0'

// GitHub 镜像站列表
const GITHUB_MIRRORS = [
    { name: 'ghfast.top', url: 'https://ghfast.top/' },
    { name: 'gh.llkk.cc', url: 'https://gh.llkk.cc/' },
    { name: 'github.moeyy.xyz', url: 'https://github.moeyy.xyz/' },
    { name: 'gh-proxy.com', url: 'https://gh-proxy.com/' },
    { name: 'ghproxy.cc', url: 'https://ghproxy.cc/' },
]

// 测试镜像站延迟
async function testMirrorLatency(mirrorUrl) {
    const https = require('https')
    const { URL } = require('url')
    const testUrl = mirrorUrl + 'https://api.github.com/repos/jinghuashang/Hydrogen-Music/releases/latest'
    const parsed = new URL(testUrl)
    
    return new Promise((resolve) => {
        const startTime = Date.now()
        const options = {
            hostname: parsed.hostname,
            port: parsed.port || 443,
            path: parsed.pathname + parsed.search,
            method: 'HEAD',
            timeout: 3000,
            headers: {
                'User-Agent': 'Hydrogen-Music',
            }
        }
        const req = https.request(options, (res) => {
            res.resume()
            resolve({
                url: mirrorUrl,
                latency: Date.now() - startTime,
                success: res.statusCode >= 200 && res.statusCode < 400
            })
        })
        req.on('error', () => resolve({ url: mirrorUrl, latency: Infinity, success: false }))
        req.on('timeout', () => {
            req.destroy()
            resolve({ url: mirrorUrl, latency: Infinity, success: false })
        })
        req.end()
    })
}

// 获取最快的镜像站
// 镜像探测结果缓存：同一会话内 10 分钟内复用，避免每次检查更新都花几百毫秒重新测速
let mirrorProbeCache = { at: 0, url: '' }

async function getFastestMirror() {
    const settings = settingsStore.get('settings')
    const autoMirror = settings?.other?.autoMirror !== false
    const customMirror = settings?.other?.githubMirror || ''
    
    // 如果用户禁用自动镜像选择，使用自定义镜像或官方源
    if (!autoMirror) {
        return customMirror || ''
    }
    if (Date.now() - mirrorProbeCache.at < 10 * 60 * 1000) return mirrorProbeCache.url
    
    // 并发测试所有镜像站
    const results = await Promise.all(GITHUB_MIRRORS.map(m => testMirrorLatency(m.url)))
    const successful = results.filter(r => r.success).sort((a, b) => a.latency - b.latency)
    
    if (successful.length > 0) {
        console.log(`[mirror] Fastest mirror: ${successful[0].url} (${successful[0].latency}ms)`)
        mirrorProbeCache = { at: Date.now(), url: successful[0].url }
        return successful[0].url
    }

    console.log('[mirror] No mirror available, using official source')
    mirrorProbeCache = { at: Date.now(), url: '' }
    return ''
}


let myWindow = null

// 统一来源校验：所有 IPC（含 background/createWindow 中后注册的通道）只接受主窗口主框架的调用
const { ipcMain: ipcGuard } = require('electron')
const isTrustedIpc = (event) => {
    try {
        if (myWindow
            && event.sender === myWindow.webContents
            && event.senderFrame === myWindow.webContents.mainFrame) {
            return true
        }
        // 桌面歌词是独立 BrowserWindow，它自身的关闭/锁定/播放控制通道也要放行
        const lyricWin = DesktopLyric.win
        return !!lyricWin
            && !lyricWin.isDestroyed()
            && event.sender === lyricWin.webContents
            && event.senderFrame === lyricWin.webContents.mainFrame
    } catch {
        return false
    }
}
if (!ipcGuard._hmGuarded) {
    const originalHandle = ipcGuard.handle.bind(ipcGuard)
    const originalOn = ipcGuard.on.bind(ipcGuard)
    ipcGuard.handle = (channel, listener) => originalHandle(channel, (event, ...args) => {
        if (!isTrustedIpc(event)) throw new Error('ipc: untrusted sender')
        return listener(event, ...args)
    })
    ipcGuard.on = (channel, listener) => originalOn(channel, (event, ...args) => {
        if (!isTrustedIpc(event)) return
        listener(event, ...args)
    })
    ipcGuard._hmGuarded = true
}
//electron单例
const gotTheLock = app.requestSingleInstanceLock()

if (!gotTheLock) {
    app.quit()
} else {
app.on('second-instance', (event, commandLine, workingDirectory) => {
    if (myWindow) {
        if (myWindow.isMinimized()) myWindow.restore()
        if (!myWindow.isVisible()) myWindow.show()
        myWindow.focus()
    }
})

app.whenReady().then(() => {
    // 自动授权媒体设备权限（麦克风/摄像头/屏幕共享）
    session.defaultSession.setPermissionRequestHandler((webContents, permission, callback, details) => {
        // 仅主窗口主框架且仅本应用页面可申请媒体权限
        const allowed = ['media', 'display-capture', 'mediaKeySystem']
        const requestingUrl = String(details?.requestingUrl || webContents.getURL() || '')
        const isMainWindow = !!myWindow && webContents === myWindow.webContents
        const isAppOrigin =
            requestingUrl.startsWith('file://') ||
            requestingUrl.startsWith('http://localhost:5173/') ||
            requestingUrl.startsWith('http://127.0.0.1:5173/')
        callback(isMainWindow && allowed.includes(permission) && isAppOrigin && details?.isMainFrame !== false)
    })
    session.defaultSession.setPermissionCheckHandler((webContents, permission) => {
        // 同步权限检查默认拒绝，仅放行主窗口的媒体类权限
        return !!myWindow && webContents === myWindow.webContents && ['media', 'mediaKeySystem'].includes(permission)
    })
    createWindow()
    app.on('activate', () => {
        if (BrowserWindow.getAllWindows().length === 0) createWindow()
    })
})

app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') app.quit()
})

app.on('will-quit', () => {
    // 注销所有快捷键
    globalShortcut.unregisterAll()
  })
}
const createWindow = () => {
    process.env.DIST = path.join(__dirname, './')
    const indexHtml = path.join(process.env.DIST, 'dist/index.html')
    const winstate = new Winstate({
        //自定义默认窗口大小
        defaultWidth: 1024,
        defaultHeight: 672,
    })
    const win = new BrowserWindow({
        minWidth: 1024,
        minHeight: 672,
        frame: false,
        title: "Hydrogen Music",
        icon: path.resolve(__dirname, './src/assets/icon/icon.ico'),
        backgroundColor: '#fff',
        //记录窗口大小
        ...winstate.winOptions,
        show: false,
        webPreferences: {
            //预加载脚本
            preload: path.resolve(__dirname, './src/electron/preload.js'),
            // dev 下页面来源是 http://localhost:5173，读取 file:// 本地音乐会被同源策略拦截，
            // 打包后页面本身是 file:// 不受影响。这里仅在 dev 关闭该限制方便调试本地曲库。
            webSecurity: !(process.resourcesPath && process.resourcesPath.indexOf('\\node_modules\\') !== -1),
        }
    })
    myWindow = win
    // 导航与弹窗守卫：外部页面不得进入特权窗口（preload 桥会随导航注入）
    win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    const navigateGuard = (event, target) => {
        const current = win.webContents.getURL()
        let ok = false
        try {
            const a = new URL(target)
            const b = new URL(current)
            ok = a.origin === b.origin && a.protocol === b.protocol && (a.protocol !== 'file:' || a.pathname === b.pathname)
        } catch {
            ok = false
        }
        if (!ok) {
            event.preventDefault()
            if (/^https?:/i.test(target)) shell.openExternal(target)
        }
    }
    win.webContents.on('will-navigate', navigateGuard)
    win.webContents.on('will-redirect', navigateGuard)
    win.webContents.on('will-frame-navigate', navigateGuard)
    win.once('ready-to-show', () => {
        win.show()
        if(process.resourcesPath.indexOf('\\node_modules\\') == -1) {
            checkForUpdate(win)
        }
    })
    winstate.manage(win)
    win.on('close', async (event) => {
        event.preventDefault()
        const settings = settingsStore.get('settings')
        if(settings?.other?.quitApp == 'minimize') {
            win.hide()
        } else if(settings?.other?.quitApp == 'quit') {
            win.webContents.send('player-save')
            // 渲染进程无响应时兜底退出，避免窗口永远关不掉
            setTimeout(() => { if (!win.isDestroyed()) win.destroy() }, 3000)
        } else {
            // 配置缺失或未知值时直接退出
            win.destroy()
        }
    })
    // 手动检测更新
    const { ipcMain } = require('electron')
    ipcMain.handle('start-update-download', async () => startUpdateDownload(win))
    ipcMain.handle('open-update-download', async () => {
        const openUrl = pendingUpdate?.openUrl
            || 'https://github.com/jinghuashang/Hydrogen-Music/releases'
        if (!/^https:\/\//i.test(String(openUrl))) return false
        try {
            await shell.openExternal(openUrl)
            return true
        } catch {
            return false
        }
    })
    ipcMain.handle('install-update', async () => {
        if (!pendingUpdate || !pendingUpdate.savePath) return 'not-ready'
        // 安装前重新校验磁盘文件，避免下载完成到点击安装之间被替换（TOCTOU）
        try {
            const crypto = require('crypto')
            const hash = crypto.createHash('sha256')
            await new Promise((resolve, reject) => {
                fs.createReadStream(pendingUpdate.savePath)
                    .on('data', (chunk) => hash.update(chunk))
                    .on('error', reject)
                    .on('end', resolve)
            })
            const expect = String(pendingUpdate.digest || '').replace(/^sha256:/, '')
            if (!expect || hash.digest('hex') !== expect) {
                try { fs.unlinkSync(pendingUpdate.savePath) } catch (e) {}
                pendingUpdate = null
                return 'failed'
            }
        } catch {
            return 'failed'
        }
        const { shell } = require('electron')
        const err = await shell.openPath(pendingUpdate.savePath)
        if (err) {
            // 保留 savePath 以便重试时直接重新校验+安装（start-update-download 会返回 ready）
            return 'failed'
        }
        setTimeout(() => { app.exit(0) }, 800)
        return 'started'
    })
    ipcMain.on('cancel-auto-download-update', () => {
        if (autoUpdateCancelFn) autoUpdateCancelFn()
    })
    ipcMain.handle('manual-check-update', async () => {
        const currentVersion = require('./package.json').version
        const settings = settingsStore.get('settings') || {}
        const source = normalizeUpdateSource(settings?.other?.updateSource)
        try {
            const result = await checkUpdate({
                currentVersion,
                source,
                platform: process.platform,
                arch: process.arch,
            })
            if (!result?.hasUpdate || !result.pending) {
                if (result?.error) console.warn(`[update] manual check: ${result.error}`)
                else console.log(`[update] manual check: current=${currentVersion} source=${source} -> no update`)
                return { hasUpdate: false, ...(result?.error ? { error: result.error } : {}) }
            }
            // 主进程持有下载地址与摘要；渲染层只能触发下载/安装，不能指定 URL
            pendingUpdate = { ...result.pending }
            console.log(`[update] manual check: current=${currentVersion} latest=${result.version} source=${result.sourceUsed} -> update available`)
            return {
                hasUpdate: true,
                version: result.version,
                digest: result.pending.digest,
                isWindows: process.platform === 'win32',
                releaseBody: result.releaseBody || '',
                source: result.sourceUsed || source,
            }
        } catch (e) {
            return { hasUpdate: false, error: '检查更新失败' }
        }
    })
    // 桌面音频源捕获（用于听歌识曲-系统音频模式）
    const { ipcMain: mainIpc, desktopCapturer } = require('electron')
    mainIpc.handle('get-desktop-sources', async () => {
        const sources = await desktopCapturer.getSources({ types: ['screen'] })
        return sources.map(s => ({ id: s.id, name: s.name }))
    })

    //api初始化 - 等待服务器就绪后再加载前端
    startNeteaseMusicApi().then(() => {
        console.log('[background] NCM API server ready')
        if(process.resourcesPath.indexOf('\\node_modules\\') != -1)
            win.loadURL('http://localhost:5173/')
        else
            win.loadFile(indexHtml)
    }).catch(err => {
        console.error('[background] NCM API server failed to start:', err)
        // 即使失败也加载前端，让用户看到界面
        if(process.resourcesPath.indexOf('\\node_modules\\') != -1)
            win.loadURL('http://localhost:5173/')
        else
            win.loadFile(indexHtml)
    })
    //ipcMain初始化
    IpcMainEvent(win, app)
    logger.bindIpc()
    MusicDownload(win)
    LocalFiles(win, app)
    InitTray(win, app, path.resolve(__dirname, './src/assets/icon/icon.ico'))
    registerShortcuts(win)
    // 任务栏歌词（仅 Windows，设置里开启后启动即恢复）
    const savedOther = settingsStore.get('settings')?.other || {}
    setTaskbarStyle(styleFromSettings(savedOther))
    applyTaskbarLyric(savedOther.taskbarLyric === true)
    // 桌面歌词（独立窗口 + 置顶锁定）
    DesktopLyric.init(win)
}

async function checkForUpdate(win) {
    const currentVersion = require('./package.json').version
    const settings = settingsStore.get('settings')
    const autoUpdate = settings?.other?.autoUpdate !== false

    // 如果禁用自动更新，直接返回
    if (!autoUpdate) {
        console.log('[update] Auto update disabled')
        return
    }

    try {
        const source = normalizeUpdateSource(settings?.other?.updateSource)
        const result = await checkUpdate({
            currentVersion,
            source,
            platform: process.platform,
            arch: process.arch,
        })
        if (!result?.hasUpdate || !result.pending) {
            if (result?.error) console.warn(`[update] auto check: ${result.error}`)
            else console.log(`[update] auto check: current=${currentVersion} source=${source} -> no update`)
            return
        }
        console.log(`[update] auto check: current=${currentVersion} latest=${result.version} source=${result.sourceUsed} -> update available`)
        pendingUpdate = { ...result.pending }
        win.webContents.send('check-update', {
            version: result.version,
            digest: result.pending.digest,
            isWindows: process.platform === 'win32',
            releaseBody: result.releaseBody || '',
            source: result.sourceUsed || source,
        })
        // 下载由主进程发起（渲染层不接触 URL/摘要）
        if (process.platform === 'win32') startUpdateDownload(win)
    } catch (e) {
        console.warn('[update] auto check failed:', e && e.message)
    }
}

// 自动下载更新（带重定向上限与 SHA-256 校验）；下载完成后由用户确认安装
let autoUpdateCancelFn = null
let pendingUpdate = null
let downloadInFlight = false

async function startUpdateDownload(win) {
    if (!pendingUpdate) return 'not-ready'
    if (pendingUpdate.savePath) return 'ready'
    if (downloadInFlight) return 'started'
    downloadInFlight = true
    // 先注册取消钩子，避免镜像探测期间无法取消
    let cancelled = false
    autoUpdateCancelFn = () => { cancelled = true }
    try {
        // 官方源使用 Mirror酱 返回的带时效地址（不走 GitHub 镜像前缀）；
        // GitHub 源继续用镜像加速资产下载，摘要来自官方 API，内容被篡改会在校验时失败
        let url = pendingUpdate.remoteUrl
        if (!/^https:\/\//i.test(String(url || ''))) {
            autoUpdateCancelFn = null
            downloadInFlight = false
            win.webContents.send('auto-update-status', { status: 'failed', error: '下载地址无效' })
            return 'failed'
        }
        if (pendingUpdate.useMirror !== false) {
            const mirror = await getFastestMirror()
            if (mirror) {
                let ok = false
                try {
                    const u = new URL(String(mirror))
                    ok = u.protocol === 'https:'
                } catch {}
                if (ok) url = String(mirror).replace(/\/?$/, '/') + pendingUpdate.remoteUrl
            }
        }
        autoUpdateCancelFn = null
        if (cancelled) { downloadInFlight = false; return 'cancelled' }
        autoDownloadAndInstall(win, url, pendingUpdate.digest)
        return 'started'
    } catch (e) {
        autoUpdateCancelFn = null
        downloadInFlight = false
        win.webContents.send('auto-update-status', { status: 'failed', error: '下载启动失败' })
        return 'failed'
    }
}
function autoDownloadAndInstall(win, url, expectedDigest = '') {
    const https = require('https')
    const fs = require('fs')
    const os = require('os')
    const crypto = require('crypto')

    const tempDir = os.tmpdir()
    const fallbackName = process.platform === 'win32'
        ? `Hydrogen.Music.Setup.${String(pendingUpdate?.version || 'update').replace(/-preview\./i, '-preview.')}.exe`
        : `Hydrogen.Music.${String(pendingUpdate?.version || 'update')}`
    const rawName = (url.split('/').pop() || '').split('?')[0] || fallbackName
    const fileName = (process.platform === 'win32' && !/\.exe$/i.test(rawName)) ? fallbackName : (rawName || fallbackName)
    const savePath = path.join(tempDir, fileName)

    let currentReq = null
    let cancelled = false

    const formatSize = (bytes) => {
        if (bytes < 1024) return bytes + ' B'
        if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + ' KB'
        return (bytes / 1024 / 1024).toFixed(1) + ' MB'
    }
    const fail = (error) => {
        if (cancelled) return
        autoUpdateCancelFn = null
        downloadInFlight = false
        win.setProgressBar(-1)
        win.webContents.send('auto-update-status', { status: 'failed', error })
    }

    win.webContents.send('auto-update-status', { status: 'downloading', progress: 0, totalSize: 0, downloadedSize: 0 })

    autoUpdateCancelFn = () => {
        cancelled = true
        autoUpdateCancelFn = null
        downloadInFlight = false
        try { if (currentReq) currentReq.destroy(new Error('cancelled')) } catch (e) {}
        try { fs.unlinkSync(savePath + '.part') } catch (e) {}
        try { fs.unlinkSync(savePath) } catch (e) {}
        win.setProgressBar(-1)
        win.webContents.send('auto-update-status', { status: 'failed', error: '已取消下载' })
    }

    // 断点续传 + 失败重试：更新包通常 150MB+，单连接一次失败就整包重下代价太大。
    // 用 <file>.part 保存中间状态，重试时带 Range 续传；下载完成后再整体校验 SHA-256。
    const partPath = savePath + '.part'
    const maxAttempts = 3
    const agent = new https.Agent({ keepAlive: true, maxSockets: 1 })

    const existingSize = () => {
        try {
            const st = fs.statSync(partPath)
            return st.isFile() ? st.size : 0
        } catch {
            return 0
        }
    }

    const hashFile = (filePath) => new Promise((resolve, reject) => {
        const hash = crypto.createHash('sha256')
        fs.createReadStream(filePath)
            .on('data', (chunk) => hash.update(chunk))
            .on('error', reject)
            .on('end', () => resolve(hash.digest('hex')))
    })

    const finish = async () => {
        win.setProgressBar(-1)
        if (expectedDigest && expectedDigest.startsWith('sha256:')) {
            const actual = await hashFile(partPath)
            if (actual !== expectedDigest.slice('sha256:'.length)) {
                try { fs.unlinkSync(partPath) } catch (e) {}
                fail('安装包校验失败，已取消安装')
                return
            }
        }
        try {
            fs.renameSync(partPath, savePath)
        } catch (e) {
            fail('写入文件失败')
            return
        }
        autoUpdateCancelFn = null
        downloadInFlight = false
        pendingUpdate = { ...(pendingUpdate || {}), savePath }
        win.webContents.send('auto-update-status', { status: 'ready', version: pendingUpdate.version || '' })
    }

    const attempt = (target, redirects, attemptIndex) => {
        if (cancelled) return
        if (redirects <= 0) {
            if (attemptIndex < maxAttempts) return attempt(url, 5, attemptIndex + 1)
            fail('重定向次数超限')
            return
        }
        const offset = existingSize()
        const headers = offset > 0 ? { Range: `bytes=${offset}-` } : {}
        const req = https.get(target, { headers, agent }, (res) => {
            if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
                res.resume()
                if (!/^https:\/\//i.test(String(res.headers.location))) {
                    fail('下载重定向协议不受支持')
                    return
                }
                attempt(res.headers.location, redirects - 1, attemptIndex)
                return
            }
            // 206 = 续传成功；200 = 服务端不支持 Range，从头写
            if (res.statusCode !== 200 && res.statusCode !== 206) {
                res.resume()
                if (attemptIndex < maxAttempts) return attempt(target, redirects, attemptIndex + 1)
                fail('下载失败')
                return
            }
            const resumed = res.statusCode === 206
            let startOffset = 0
            let total = 0
            if (resumed) {
                const cr = String(res.headers['content-range'] || '')
                const m = cr.match(/bytes (\d+)-(\d+)\/(\d+)/)
                if (m) {
                    startOffset = Number(m[1])
                    total = Number(m[3])
                }
            } else {
                total = parseInt(res.headers['content-length'], 10) || 0
            }
            const MAX_UPDATE_BYTES = 400 * 1024 * 1024
            if (total > MAX_UPDATE_BYTES) {
                res.resume()
                fail('安装包超出大小限制')
                return
            }
            let downloaded = startOffset
            const file = fs.createWriteStream(partPath, { flags: resumed ? 'a' : 'w' })
            file.on('error', () => {
                try { fs.unlinkSync(partPath) } catch (e) {}
                fail('写入文件失败')
            })
            res.on('data', (chunk) => {
                downloaded += chunk.length
                if (total > 0) {
                    const progress = Math.round(downloaded / total * 100)
                    win.webContents.send('auto-update-status', {
                        status: 'downloading',
                        progress,
                        totalSize: formatSize(total),
                        downloadedSize: formatSize(downloaded),
                    })
                    win.setProgressBar(progress / 100)
                }
            })
            res.on('error', () => {
                file.close(() => {
                    if (cancelled) return
                    if (attemptIndex < maxAttempts) attempt(target, redirects, attemptIndex + 1)
                    else fail('下载中断')
                })
            })
            res.pipe(file)
            file.on('finish', () => {
                file.close(() => {
                    if (cancelled) return
                    if (total > 0 && downloaded < total) {
                        if (attemptIndex < maxAttempts) return attempt(target, redirects, attemptIndex + 1)
                        fail('下载不完整')
                        return
                    }
                    finish().catch(() => fail('安装包校验失败，已取消安装'))
                })
            })
        })
        currentReq = req
        req.on('error', () => {
            if (cancelled) return
            if (attemptIndex < maxAttempts) attempt(target, redirects, attemptIndex + 1)
            else fail('网络连接失败')
        })
        req.setTimeout(60000, () => req.destroy(new Error('download timeout')))
    }

    attempt(url, 5, 0)

}


process.env['ELECTRON_DISABLE_SECURITY_WARNINGS'] = 'true';