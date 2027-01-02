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

// 渠道只过滤候选版本；同版本转正后不能再退回预览构建。
function isNewerVersion(latest, current) {
    return compareVersions(latest, current) > 0
}

// 清单和文件长度只从 GitHub 获取，不能让下载镜像决定校验依据。
function isGithubReleaseUrl(url) {
    return url.protocol === 'https:' && !url.port && !url.username && !url.password
        && ['github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com'].includes(url.hostname)
}

async function githubRequest(url, method = 'GET', timeout = 15000) {
    let target = new URL(url)
    for (let redirects = 0; redirects < 5; redirects++) {
        const res = await new Promise((resolve, reject) => {
            const req = https.request({
                hostname: target.hostname,
                path: target.pathname + target.search,
                method,
                headers: { 'User-Agent': 'Hydrogen-Music', Accept: 'application/vnd.github.v3+json' },
            }, resolve)
            req.on('error', reject)
            req.setTimeout(timeout, () => req.destroy(new Error('请求超时')))
            req.end()
        })
        const status = res.statusCode
        if (status >= 300 && status < 400 && res.headers.location) {
            res.resume()
            target = new URL(res.headers.location, target)
            if (!isGithubReleaseUrl(target)) throw new Error('更新地址不可信')
            continue
        }
        if (method === 'HEAD' || status !== 200) {
            res.resume()
            return { status, size: Number(res.headers['content-length']) }
        }
        res.setEncoding('utf8')
        let body = ''
        for await (const chunk of res) body += chunk
        return { status, body }
    }
    throw new Error('重定向次数超限')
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

function parseLatestYml(text) {
    const content = String(text || '')
    const version = (content.match(/^version:\s*['"]?([^'"\s]+)['"]?\s*$/m) || [])[1]
    // 只读取顶层 sha512；files 列表里的哈希属于同一构建产物
    const sha512 = (content.match(/^sha512:\s*['"]?([A-Za-z0-9+/=]+)['"]?\s*$/m) || [])[1]
    const size = Number((content.match(/^\s+size:\s*(\d+)\s*$/m) || [])[1]) || 0
    return sha512 ? { version: version || '', sha512, size } : null
}

const GITHUB_RELEASES_PAGE = 'https://github.com/jinghuashang/Hydrogen-Music/releases'
const MAX_RUST_BYTES = 300 * 1024 * 1024

function desktopTag(tag, allowPrerelease) {
    if (typeof tag !== 'string') return null
    const isRust = tag.startsWith('rust-v')
    if (isRust && !allowPrerelease) return null
    const version = isRust ? tag.slice('rust-v'.length) : tag.replace(/^v/i, '')
    const parsed = parseVersion(version)
    if (!parsed || (!allowPrerelease && parsed.preview !== null)) return null
    if (isRust) {
        const { base, preview } = parsed
        if (preview !== null && (!Number.isSafeInteger(preview) || preview < 1)) return null
        if (version !== (preview === null ? base : `${base}-preview.${preview}`)) return null
    }
    return { tag, version, isRust }
}

function rustPackage(version, platform, arch) {
    // Preview 00002 起沿用桌面端文件名；Rust 入口只下载绿色版，不匹配 Setup。
    const legacy = version === '0.3.0-preview.1'
    if (platform === 'win32' && arch === 'x64') {
        return legacy ? `hydrogen-music-rust-${version}-windows-x64.exe` : `Hydrogen.Music.${version}.exe`
    }
    if (platform === 'darwin' && (arch === 'arm64' || arch === 'x64')) {
        return legacy ? `hydrogen-music-rust-${version}-macos-${arch}.zip` : `Hydrogen.Music-${version}-${arch}-mac.zip`
    }
    if (!legacy && platform === 'linux' && arch === 'x64') return `Hydrogen.Music-${version}-linux-x64.AppImage`
    return null
}

function packageName({ version, isRust }, platform, arch) {
    return isRust ? rustPackage(version, platform, arch) : `Hydrogen.Music.Setup.${version}.exe`
}

function releaseAsset(release, info, platform, arch) {
    const name = packageName(info, platform, arch)
    if (!name || !Array.isArray(release.assets)) return null
    const url = `${GITHUB_RELEASES_PAGE}/download/${info.tag}/${name}`
    const file = release.assets.find(a => a?.name === name && a.browser_download_url === url)
    if (!file || !info.isRust) return file ?? null
    if (!Number.isSafeInteger(file.size) || file.size < 1 || file.size > MAX_RUST_BYTES
        || typeof file.digest !== 'string' || !/^sha256:[a-fA-F0-9]{64}$/.test(file.digest)) return null
    return file
}

function selectGithubRelease(releases, { allowPrerelease = false, platform = process.platform, arch = process.arch } = {}) {
    let best = null
    for (const release of releases) {
        if (!release || release.draft || (!allowPrerelease && release.prerelease)) continue
        const info = desktopTag(release.tag_name, allowPrerelease)
        if (!info || (best && !isNewerVersion(info.version, best.version))) continue
        const asset = releaseAsset(release, info, platform, arch)
        // Rust 先选版本，再决定能否直接下载。缺包时保留新版发布页，不能退回旧包或 Setup。
        if (!asset && !info.isRust) continue
        best = { release, asset, version: info.version, isRust: info.isRust }
    }
    return best
}

async function atomAsset(info, platform, arch) {
    const name = packageName(info, platform, arch)
    if (!name) return null
    const base = `${GITHUB_RELEASES_PAGE}/download/${info.tag}`
    const manifest = await githubRequest(`${base}/${info.isRust ? 'SHA256SUMS.txt' : 'latest.yml'}`, 'GET', 9000)
    if (manifest.status !== 200) return null
    const url = `${base}/${name}`
    const asset = { name, browser_download_url: url }
    if (info.isRust) {
        for (const [, hash, file] of manifest.body.matchAll(/^([a-fA-F0-9]{64}) [ *](.+)$/gm)) {
            if (file === name) {
                asset.digest = `sha256:${hash}`
                break
            }
        }
        if (!asset.digest) return null
    } else {
        const yml = parseLatestYml(manifest.body)
        if (!yml || (yml.version && yml.version !== info.version)) return null
        asset.digest = `sha512:${yml.sha512}`
        asset.size = yml.size
    }
    const head = await githubRequest(url, 'HEAD', 7000)
    if (head.status !== 200) return null
    if (info.isRust) asset.size = head.size
    return asset
}

// GitHub API 限额时，从 Atom 找标签；两个桌面版本使用不同的校验清单。
async function fetchLatestGithubReleaseFallback(options = {}) {
    const { allowPrerelease = false, platform = process.platform, arch = process.arch } = options
    let feed
    try {
        feed = await githubRequest(`${GITHUB_RELEASES_PAGE}.atom`, 'GET', 12000)
    } catch { return null }
    if (feed.status !== 200 || !feed.body) return null
    const candidates = []
    for (const [, entry] of feed.body.matchAll(/<entry>([\s\S]*?)<\/entry>/g)) {
        const link = entry.match(/<link[^>]*href="[^"]*\/releases\/tag\/([^"]+)"/i)
        if (!link) continue
        const info = desktopTag(decodeXmlEntities(link[1]), allowPrerelease)
        if (!info) continue
        const content = entry.match(/<content[^>]*>([\s\S]*?)<\/content>/i)
        candidates.push({ ...info, body: content ? decodeXmlEntities(content[1]).trim() : '' })
    }
    candidates.sort((a, b) => compareVersions(b.version, a.version))
    for (const info of candidates) {
        const asset = await atomAsset(info, platform, arch).catch(() => null)
        if (!asset && !info.isRust) continue
        return selectGithubRelease([{
            tag_name: info.tag, body: info.body, html_url: `${GITHUB_RELEASES_PAGE}/tag/${info.tag}`,
            assets: asset ? [asset] : [],
        }], options)
    }
    return null
}

async function fetchLatestGithubRelease(options = {}) {
    const repo = 'https://api.github.com/repos/jinghuashang/Hydrogen-Music'
    const urls = [`${repo}/releases?per_page=30`]
    // /latest 不含预览版，不能让它提前截断预览渠道的 Atom 回退。
    if (!options.allowPrerelease) urls.push(`${repo}/releases/latest`)
    for (const url of urls) {
        try {
            const { status, body } = await githubRequest(url)
            if (status !== 200) continue
            const data = JSON.parse(body)
            const best = selectGithubRelease(Array.isArray(data) ? data : [data], options)
            if (best) return best
        } catch { continue }
    }
    return fetchLatestGithubReleaseFallback(options)
}

async function checkGithubUpdate(options) {
    const { currentVersion, platform = process.platform, useMirror } = options
    const fetched = await fetchLatestGithubRelease(options)
    if (!fetched) return { hasUpdate: false, error: '网络连接失败，请手动查看更新' }
    const { release, version, asset, isRust } = fetched
    const sourceUsed = useMirror ? 'githubMirror' : 'github'
    if (!isNewerVersion(version, currentVersion)) return { hasUpdate: false, version, sourceUsed }
    const pending = {
        action: 'page', version, isRust, source: 'github',
        openUrl: `${GITHUB_RELEASES_PAGE}/tag/${release.tag_name}`,
    }
    if (asset && (isRust || platform === 'win32')) {
        if (!isRust && !/^(sha256:[a-f0-9]{64}|sha512:[A-Za-z0-9+/]+={0,2})$/.test(String(asset.digest || ''))) {
            return { hasUpdate: false, error: '更新包缺少校验摘要' }
        }
        pending.action = isRust ? 'portable' : 'install'
        pending.remoteUrl = asset.browser_download_url
        pending.digest = isRust ? asset.digest.toLowerCase() : asset.digest
        pending.useMirror = useMirror === true
        if (isRust) pending.size = asset.size
    }
    return {
        hasUpdate: true,
        version,
        versionDisplay: displayVersion(version),
        releaseBody: release.body || '',
        sourceUsed,
        pending,
    }
}

async function checkUpdate({
    currentVersion,
    source = 'official',
    channel = '',
    platform = process.platform,
    arch = process.arch,
    cdk = mirrorChyan.DEFAULT_CDK,
    timeoutMs = 8000,
    hosts = mirrorChyan.MIRROR_HOSTS,
    logger = null,
} = {}) {
    const normalizedSource = normalizeUpdateSource(source)
    const allowPrerelease = resolveUpdateChannel(channel, currentVersion) === 'preview'
    const options = { currentVersion, allowPrerelease, platform, arch, useMirror: normalizedSource !== 'github' }
    if (normalizedSource !== 'official') return checkGithubUpdate(options)

    // 预览包可能只在 GitHub 发布，不能因为官方源已返回旧版就停止检查。
    const [mirror, github] = await Promise.all([
        mirrorChyan.fetchLatestMirror({ cdk, channel: allowPrerelease ? 'beta' : 'stable', platform, arch, hosts, timeoutMs }),
        allowPrerelease ? checkGithubUpdate(options) : null,
    ])
    const { version } = mirror
    if (!mirror.ok || !parseVersion(version) || (!allowPrerelease && isPreviewVersion(version))) {
        const warning = `[update] 官方源未提供有效版本（${mirror.code ?? 'VERSION'}），回退 GitHub 更新源`
        if (logger?.warn) logger.warn(warning)
        else console.warn(warning)
        return github ?? checkGithubUpdate(options)
    }
    if (github?.hasUpdate) {
        // 官方源可能返回补零的构建号；同号独立版也不能当作 Electron 安装器。
        const order = compareVersions(github.version, version)
        if (order > 0 || (order === 0 && github.pending.isRust)) return github
    }
    if (!isNewerVersion(version, currentVersion)) {
        if (github?.error) return github
        return { hasUpdate: false, version, sourceUsed: 'official' }
    }
    if (!mirror.url || !mirror.digest) {
        const fallback = github ?? await checkGithubUpdate(options)
        if (fallback.hasUpdate) {
            return { ...fallback, warning: `官方源有新版本 ${displayVersion(version)}，但未返回可用下载包，已切换至 GitHub 更新源` }
        }
        return { hasUpdate: false, error: `发现新版本 ${displayVersion(version)}，官方源暂不可下载，请切换其他更新源` }
    }
    return {
        hasUpdate: true,
        version,
        versionDisplay: displayVersion(version),
        releaseBody: mirror.releaseNote || '',
        sourceUsed: 'official',
        pending: {
            action: platform === 'win32' ? 'install' : 'page',
            version,
            remoteUrl: mirror.url,
            digest: mirror.digest,
            source: 'official',
            openUrl: mirror.url,
            useMirror: false,
        },
    }
}

async function verifyFileDigest(filePath, expectedDigest, expectedSize) {
    const raw = String(expectedDigest || '').trim()
    const idx = raw.indexOf(':')
    if (idx <= 0) return false
    const algorithm = raw.slice(0, idx).toLowerCase()
    const expected = raw.slice(idx + 1)
    if (!['sha256', 'sha512'].includes(algorithm) || !expected) return false
    if (expectedSize !== undefined) {
        const stat = await fs.promises.lstat(filePath)
        if (!stat.isFile() || stat.size !== expectedSize) return false
    }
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
    isGithubReleaseUrl,
    parseLatestYml,
    fetchLatestGithubRelease,
    fetchLatestGithubReleaseFallback,
    checkGithubUpdate,
    checkUpdate,
    verifyFileDigest,
}
