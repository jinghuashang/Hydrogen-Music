/**
 * 应用更新源检查（主进程使用）：
 * - official: Mirror酱官方源优先，当前平台无包/网络失败时回退 GitHub 更新通道
 * - github: GitHub Release 原始直连
 * - githubMirror: GitHub Release + 镜像加速下载
 *
 * 纯 Node 实现，不依赖 Electron，便于独立验证。
 * 安全：下载地址与摘要只返回给主进程保存，绝不把 CDK / 带签名 URL 写入日志。
 */
const https = require('https')
const mirrorChyan = require('./mirrorChyan')
const {
    parseVersion,
    compareVersions,
    displayVersion,
    isPreviewVersion,
} = require('../../scripts/version-info.cjs')

const UPDATE_SOURCES = ['official', 'github', 'githubMirror']

function normalizeUpdateSource(value) {
    return UPDATE_SOURCES.includes(value) ? value : 'official'
}

function isNewerVersion(latest, current) {
    if (!parseVersion(latest) || !parseVersion(current)) {
        return String(latest).localeCompare(String(current)) > 0
    }
    return compareVersions(latest, current) > 0
}

// 带重定向上限的 HTTPS GET（避免被无限重定向挂死）
function httpsGetText(urlStr, maxRedirects = 5, timeoutMs = 15000) {
    return new Promise((resolve, reject) => {
        const request = (target, redirects) => {
            if (redirects <= 0) {
                reject(new Error('重定向次数超限'))
                return
            }
            let parsed
            try {
                parsed = new URL(target)
            } catch {
                reject(new Error('无效地址'))
                return
            }
            const options = {
                hostname: parsed.hostname,
                port: parsed.port || (parsed.protocol === 'https:' ? 443 : 80),
                path: parsed.pathname + parsed.search,
                headers: {
                    'User-Agent': 'Hydrogen-Music',
                    'Accept': 'application/vnd.github.v3+json',
                },
            }
            const req = https.get(options, (res) => {
                if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
                    res.resume()
                    let next
                    try {
                        next = new URL(res.headers.location, target).toString()
                    } catch {
                        reject(new Error('无效重定向'))
                        return
                    }
                    if (!/^https?:\/\//i.test(next)) {
                        reject(new Error('不支持的下载协议'))
                        return
                    }
                    request(next, redirects - 1)
                    return
                }
                let data = ''
                res.on('data', (chunk) => data += chunk)
                res.on('end', () => resolve({ status: res.statusCode, body: data }))
                res.on('error', reject)
            })
            req.on('error', reject)
            req.setTimeout(timeoutMs, () => req.destroy(new Error('请求超时')))
        }
        request(urlStr, maxRedirects)
    })
}

// 依次尝试官方源获取最新 release（元数据只信任 GitHub 官方 API）
async function fetchLatestGithubRelease({ allowPrerelease = false } = {}) {
    const repo = 'https://api.github.com/repos/jinghuashang/Hydrogen-Music'
    const candidates = [`${repo}/releases?per_page=30`, `${repo}/releases/latest`]

    for (const url of candidates) {
        try {
            const { status, body } = await httpsGetText(url)
            if (status !== 200) continue
            const data = JSON.parse(body)
            const releases = Array.isArray(data) ? data : [data]
            let best = null
            for (const release of releases) {
                if (!release || !release.tag_name || release.draft) continue
                if (!allowPrerelease && release.prerelease) continue
                const candidate = String(release.tag_name).replace(/^v/i, '')
                // 只考虑桌面客户端版本（排除 Android 专用 Release 和非桌面资产）
                if (!parseVersion(candidate)) continue
                if (!pickExeAsset(release)) continue
                if (!best) {
                    best = release
                    continue
                }
                const currentBest = String(best.tag_name).replace(/^v/i, '')
                if (isNewerVersion(candidate, currentBest)) best = release
            }
            if (best) return { release: best }
        } catch (_) {}
    }
    return null
}

function pickExeAsset(release) {
    const assets = Array.isArray(release?.assets) ? release.assets : []
    return assets.find((a) => a && typeof a.name === 'string' && a.name.includes('Setup') && a.name.endsWith('.exe'))
        || assets.find((a) => a && typeof a.name === 'string' && a.name.endsWith('.exe'))
        || null
}

const GITHUB_RELEASES_PAGE = 'https://github.com/jinghuashang/Hydrogen-Music/releases'

async function checkGithubUpdate({
    currentVersion,
    allowPrerelease,
    platform,
    useMirror,
}) {
    const fetched = await fetchLatestGithubRelease({ allowPrerelease })
    if (!fetched) {
        return { hasUpdate: false, error: '网络连接失败，请手动查看更新' }
    }
    const { release } = fetched
    const latestVersion = String(release.tag_name || '').replace(/^v/i, '')
    if (!isNewerVersion(latestVersion, currentVersion)) {
        return { hasUpdate: false, version: latestVersion, sourceUsed: useMirror ? 'githubMirror' : 'github' }
    }
    const exeAsset = pickExeAsset(release)
    if (!exeAsset) {
        return { hasUpdate: false, error: '未找到安装包' }
    }
    if (!exeAsset.digest || !String(exeAsset.digest).startsWith('sha256:')) {
        return { hasUpdate: false, error: '更新包缺少校验摘要' }
    }
    const pending = {
        version: latestVersion,
        remoteUrl: exeAsset.browser_download_url,
        digest: exeAsset.digest,
        savePath: null,
        source: 'github',
        openUrl: release.html_url || GITHUB_RELEASES_PAGE,
        useMirror: useMirror === true,
    }
    return {
        hasUpdate: true,
        version: latestVersion,
        versionDisplay: displayVersion(latestVersion),
        releaseBody: release.body || '',
        isWindows: platform === 'win32',
        pending,
        sourceUsed: useMirror ? 'githubMirror' : 'github',
    }
}

/**
 * 统一检查更新入口。
 * @returns {Promise<{hasUpdate:boolean,version?:string,versionDisplay?:string,releaseBody?:string,isWindows?:boolean,pending?:object,sourceUsed?:string,error?:string,warning?:string}>}
 */
async function checkUpdate({
    currentVersion,
    source = 'official',
    platform = process.platform,
    arch = process.arch,
    cdk = mirrorChyan.DEFAULT_CDK,
    timeoutMs = 8000,
    hosts = mirrorChyan.MIRROR_HOSTS,
    logger = null,
} = {}) {
    const normalizedSource = normalizeUpdateSource(source)
    const allowPrerelease = isPreviewVersion(currentVersion)
    const channel = allowPrerelease ? 'beta' : 'stable'
    const warn = (msg) => {
        try { (logger?.warn || console.warn)(msg) } catch {}
    }

    if (normalizedSource === 'official') {
        const mirror = await mirrorChyan.fetchLatestMirror({
            cdk,
            channel,
            platform,
            arch,
            hosts,
            timeoutMs,
        })
        if (mirror.ok) {
            const latestVersion = mirror.version
            if (!latestVersion || !parseVersion(latestVersion)) {
                warn('[update] 官方源返回了无法识别的版本号，回退 GitHub 更新源')
            } else if (!isNewerVersion(latestVersion, currentVersion)) {
                return {
                    hasUpdate: false,
                    version: latestVersion,
                    sourceUsed: 'official',
                }
            } else if (mirror.url && mirror.digest) {
                const pending = {
                    version: latestVersion,
                    remoteUrl: mirror.url,
                    digest: mirror.digest,
                    savePath: null,
                    source: 'official',
                    openUrl: mirror.url,
                    useMirror: false,
                }
                return {
                    hasUpdate: true,
                    version: latestVersion,
                    versionDisplay: displayVersion(latestVersion),
                    releaseBody: mirror.releaseNote || '',
                    isWindows: platform === 'win32',
                    pending,
                    sourceUsed: 'official',
                }
            } else {
                // 官方源已确认有新版本，但没给可用下载地址 / 摘要：按集成要求回退 GitHub 下载源
                warn('[update] 官方源未返回可用下载地址或校验摘要，回退 GitHub 更新源')
                const fallback = await checkGithubUpdate({
                    currentVersion,
                    allowPrerelease,
                    platform,
                    useMirror: true,
                })
                if (fallback.hasUpdate) {
                    return { ...fallback, warning: `官方源有新版本 ${displayVersion(latestVersion)}，但未返回可用下载包，已切换至 GitHub 更新源` }
                }
                if (fallback.error) return { ...fallback, error: `官方源有新版本但未返回可用下载包；${fallback.error}` }
                return {
                    hasUpdate: false,
                    error: `发现新版本 ${displayVersion(latestVersion)}，官方源暂不可下载，请切换其他更新源`,
                }
            }
        } else {
            // 当前平台无包 / 网络失败 / CDK 等错误：保留项目原有 GitHub 更新入口
            const noPlatform = mirror.code === 8001 || mirror.noPlatform === true
            warn(`[update] 官方源检查失败（${mirror.code}${noPlatform ? ' 无当前平台包' : ''}），回退 GitHub 更新源`)
        }
    }

    // GitHub 通道：official 回退时沿用自动/自定义镜像设置（由 getFastestMirror 决定实际前缀），
    // githubMirror 使用镜像，github 使用直连
    const useMirror = normalizedSource === 'githubMirror' || normalizedSource === 'official'
    const github = await checkGithubUpdate({
        currentVersion,
        allowPrerelease,
        platform,
        useMirror,
    })
    if (github.hasUpdate) {
        return { ...github, sourceUsed: useMirror ? 'githubMirror' : 'github' }
    }
    if (github.error) {
        if (normalizedSource === 'official') {
            return { hasUpdate: false, error: github.error }
        }
        return { hasUpdate: false, error: github.error }
    }
    return {
        hasUpdate: false,
        version: github.version,
        sourceUsed: github.sourceUsed,
    }
}

module.exports = {
    UPDATE_SOURCES,
    GITHUB_RELEASES_PAGE,
    normalizeUpdateSource,
    isNewerVersion,
    httpsGetText,
    fetchLatestGithubRelease,
    pickExeAsset,
    checkGithubUpdate,
    checkUpdate,
}
