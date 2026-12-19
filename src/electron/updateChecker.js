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
const fs = require('fs')
const crypto = require('crypto')
const mirrorChyan = require('./mirrorChyan')
const {
    parseVersion,
    compareVersions,
    displayVersion,
    isPreviewVersion,
} = require('../../scripts/version-info.cjs')

const UPDATE_SOURCES = ['official', 'github', 'githubMirror']

const UPDATE_CHANNELS = ['stable', 'preview']

function normalizeUpdateSource(value) {
    return UPDATE_SOURCES.includes(value) ? value : 'official'
}

function normalizeUpdateChannel(value) {
    if (value === 'preview' || value === 'beta') return 'preview'
    if (value === 'stable') return 'stable'
    return ''
}

function resolveUpdateChannel(channel, currentVersion) {
    return normalizeUpdateChannel(channel) || (isPreviewVersion(currentVersion) ? 'preview' : 'stable')
}

/**
 * 通道内版本比较：
 * - 正式通道沿用 SemVer（同号正式版高于预览版）
 * - 预览通道把正式版视为 build 0，因此同号的更新预览构建（如 Preview 10056）仍可升级
 */
function isNewerVersion(latest, current, { previewChannel = false } = {}) {
    const pLatest = parseVersion(latest)
    const pCurrent = parseVersion(current)
    if (!pLatest || !pCurrent) {
        return String(latest).localeCompare(String(current)) > 0
    }
    for (const key of ['major', 'minor', 'patch']) {
        if (pLatest[key] !== pCurrent[key]) return pLatest[key] > pCurrent[key]
    }
    if (!previewChannel) return compareVersions(latest, current) > 0
    const latestBuild = pLatest.preview === null ? 0 : pLatest.preview
    const currentBuild = pCurrent.preview === null ? 0 : pCurrent.preview
    return latestBuild > currentBuild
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

function decodeXmlEntities(value) {
    return String(value || '')
        .replace(/&#x([0-9a-f]+);/gi, (_, hex) => String.fromCodePoint(parseInt(hex, 16)))
        .replace(/&#(\d+);/g, (_, num) => String.fromCodePoint(Number(num)))
        .replace(/&lt;/g, '<')
        .replace(/&gt;/g, '>')
        .replace(/&quot;/g, '"')
        .replace(/&apos;/g, "'")
        .replace(/&amp;/g, '&')
}

function httpsHeadStatus(urlStr, maxRedirects = 5, timeoutMs = 8000) {
    return new Promise((resolve) => {
        const head = (target, redirects) => {
            if (redirects <= 0) return resolve(0)
            let parsed
            try { parsed = new URL(target) } catch { return resolve(0) }
            const req = https.request({
                hostname: parsed.hostname,
                port: parsed.port || 443,
                path: parsed.pathname + parsed.search,
                method: 'HEAD',
                timeout: timeoutMs,
                headers: { 'User-Agent': 'Hydrogen-Music' },
            }, (res) => {
                res.resume()
                if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
                    let next
                    try { next = new URL(res.headers.location, target).toString() } catch { return resolve(0) }
                    head(next, redirects - 1)
                    return
                }
                resolve(res.statusCode || 0)
            })
            req.on('error', () => resolve(0))
            req.on('timeout', () => { try { req.destroy() } catch {} resolve(0) })
            req.end()
        }
        head(urlStr, maxRedirects)
    })
}

function parseLatestYml(text) {
    const content = String(text || '')
    const version = (content.match(/^version:\s*['"]?([^'"\s]+)['"]?\s*$/m) || [])[1]
    // 只读取顶层 sha512；files 列表里的哈希属于同一构建产物
    const sha512 = (content.match(/^sha512:\s*['"]?([A-Za-z0-9+/=]+)['"]?\s*$/m) || [])[1]
    const size = Number((content.match(/^\s+size:\s*(\d+)\s*$/m) || [])[1]) || 0
    return sha512 ? { version: version || '', sha512, size } : null
}

/**
 * GitHub API 匿名额度（60 次/小时）耗尽时，改读 releases.atom + latest.yml，
 * 两者都不受 API 配额限制；摘要为 electron-builder 生成的 sha512。
 */
async function fetchLatestGithubReleaseFallback({ allowPrerelease = false } = {}) {
    try {
        const feed = await httpsGetText('https://github.com/jinghuashang/Hydrogen-Music/releases.atom', 5, 12000)
        if (feed.status !== 200 || !feed.body) return null
        const entries = [...feed.body.matchAll(/<entry>([\s\S]*?)<\/entry>/g)].map((m) => m[1])
        const candidates = []
        for (const entry of entries) {
            const link = entry.match(/<link[^>]*href="([^"]*\/releases\/tag\/([^"]+))"/i)
            if (!link) continue
            const tag = decodeXmlEntities(link[2])
            const version = tag.replace(/^v/i, '')
            if (!parseVersion(version)) continue
            if (!allowPrerelease && isPreviewVersion(version)) continue
            const content = entry.match(/<content[^>]*>([\s\S]*?)<\/content>/i)
            candidates.push({
                tag,
                version,
                body: content ? decodeXmlEntities(content[1]).trim() : '',
                html_url: decodeXmlEntities(link[1]),
            })
        }
        candidates.sort((a, b) => (
            isNewerVersion(a.version, b.version, { previewChannel: allowPrerelease }) ? -1
                : isNewerVersion(b.version, a.version, { previewChannel: allowPrerelease }) ? 1
                    : 0
        ))
        for (const candidate of candidates) {
            const base = `https://github.com/jinghuashang/Hydrogen-Music/releases/download/${encodeURIComponent(candidate.tag)}`
            let yml
            try {
                const res = await httpsGetText(`${base}/latest.yml`, 5, 9000)
                if (res.status !== 200) continue
                yml = parseLatestYml(res.body)
            } catch { continue }
            if (!yml || (yml.version && yml.version !== candidate.version)) continue
            const assetName = `Hydrogen.Music.Setup.${candidate.version}.exe`
            const assetUrl = `${base}/${encodeURIComponent(assetName)}`
            const status = await httpsHeadStatus(assetUrl, 5, 7000)
            if (status < 200 || status >= 400) continue
            return {
                release: {
                    tag_name: candidate.tag,
                    body: candidate.body,
                    html_url: candidate.html_url,
                    assets: [{
                        name: assetName,
                        browser_download_url: assetUrl,
                        digest: `sha512:${yml.sha512}`,
                        size: yml.size || 0,
                    }],
                },
            }
        }
    } catch (_) {}
    return null
}

// 依次尝试官方源获取最新 release（元数据只信任 GitHub 官方 API，限额时回退 Atom + latest.yml）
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
                if (isNewerVersion(candidate, currentBest, { previewChannel: allowPrerelease })) best = release
            }
            if (best) return { release: best }
        } catch (_) {}
    }
    return fetchLatestGithubReleaseFallback({ allowPrerelease })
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
    if (!isNewerVersion(latestVersion, currentVersion, { previewChannel: allowPrerelease })) {
        return { hasUpdate: false, version: latestVersion, sourceUsed: useMirror ? 'githubMirror' : 'github' }
    }
    const exeAsset = pickExeAsset(release)
    if (!exeAsset) {
        return { hasUpdate: false, error: '未找到安装包' }
    }
    if (!/^(sha256:[a-f0-9]{64}|sha512:[A-Za-z0-9+/]+={0,2})$/.test(String(exeAsset.digest || ''))) {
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
    channel: requestedChannel = '',
    platform = process.platform,
    arch = process.arch,
    cdk = mirrorChyan.DEFAULT_CDK,
    timeoutMs = 8000,
    hosts = mirrorChyan.MIRROR_HOSTS,
    logger = null,
} = {}) {
    const normalizedSource = normalizeUpdateSource(source)
    const resolvedChannel = resolveUpdateChannel(requestedChannel, currentVersion)
    const allowPrerelease = resolvedChannel === 'preview'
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
            if (allowPrerelease && mirror.releaseChannel === 'stable') {
                // 官方源当前平台只有正式版：预览渠道继续尝试 GitHub 的预览 Release
                warn('[update] 官方源暂无当前平台预览版，尝试 GitHub 预览通道')
                const previewFallback = await checkGithubUpdate({
                    currentVersion,
                    allowPrerelease: true,
                    platform,
                    useMirror: true,
                })
                if (previewFallback.hasUpdate && isPreviewVersion(previewFallback.version)) {
                    return previewFallback
                }
            }
            if (!latestVersion || !parseVersion(latestVersion)) {
                warn('[update] 官方源返回了无法识别的版本号，回退 GitHub 更新源')
            } else if (!isNewerVersion(latestVersion, currentVersion, { previewChannel: allowPrerelease })) {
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

async function verifyFileDigest(filePath, expectedDigest) {
    const raw = String(expectedDigest || '').trim()
    const idx = raw.indexOf(':')
    if (idx <= 0) return false
    const algorithm = raw.slice(0, idx).toLowerCase()
    const expected = raw.slice(idx + 1)
    if (!['sha256', 'sha512'].includes(algorithm) || !expected) return false
    const actual = await new Promise((resolve, reject) => {
        const hash = crypto.createHash(algorithm)
        fs.createReadStream(filePath)
            .on('data', (chunk) => hash.update(chunk))
            .on('error', reject)
            .on('end', () => resolve(hash.digest(algorithm === 'sha512' ? 'base64' : 'hex')))
    })
    return actual === expected
}

module.exports = {
    UPDATE_SOURCES,
    UPDATE_CHANNELS,
    GITHUB_RELEASES_PAGE,
    normalizeUpdateSource,
    normalizeUpdateChannel,
    resolveUpdateChannel,
    isNewerVersion,
    httpsGetText,
    httpsHeadStatus,
    parseLatestYml,
    fetchLatestGithubRelease,
    fetchLatestGithubReleaseFallback,
    pickExeAsset,
    checkGithubUpdate,
    checkUpdate,
    verifyFileDigest,
}
