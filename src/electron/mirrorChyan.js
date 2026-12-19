/**
 * Mirror酱（MirrorChyan 兼容协议）更新源客户端。
 *
 * 说明：
 * - 官方源走自托管镜像加速分发，只访问 mirror.jinghuashang.cn，不使用任何第三方服务。
 * - 内置默认 CDK，用户无需配置；请求签名用于官方镜像服务校验客户端身份。
 * - CDK 只参与签名与查询参数，禁止写入日志、错误消息、配置导出或遥测。
 * - 集成参考：https://github.com/MirrorChyan/docs
 */
const crypto = require('crypto')
const https = require('https')

const MIRROR_HOSTS = ['mirror.jinghuashang.cn']
const RESOURCE_ID = 'hydrogen-music'

// 内置默认 CDK（用户侧下载凭证，仅用于官方源请求）。
const DEFAULT_CDK = 'MCK-VN3DW-BS6UP-9NV4R-SYTVK'

// 官方镜像服务当前认可的客户端标识（与 Android 官方客户端一致）。
const MIRROR_CLIENT_APP_ID = 'hydrogen_android'
// 来源统计标识：在 Mirror酱后台区分桌面端来源。
const MIRROR_USER_AGENT = 'hydrogen_desktop'
const APP_SECRET_PREFIX = 'hydrogen-mirror-app-v1|'

/** 将 Mirror酱 返回的版本号（如 v0.2.8 Preview 10053）归一化为本地版本格式 */
function normalizeVersionName(raw) {
    let version = String(raw || '').trim().replace(/^v/i, '')
    if (!version) return ''
    // v0.2.8 Preview 10053 / v0.2.8 预览 10053
    let match = version.match(/^(\d+\.\d+\.\d+)\s*(?:Preview|预览)\s*(\d+)$/i)
    if (match) return `${match[1]}-preview.${match[2]}`
    // v0.2.8-preview.10053 / v0.2.8-preview-10053
    match = version.match(/^(\d+\.\d+\.\d+)-?preview[.\-]?(\d+)$/i)
    if (match) return `${match[1]}-preview.${match[2]}`
    return version
}

/** Mirror酱业务错误码 → 用户可读提示（不包含密钥、下载链接等敏感信息） */
function mirrorErrorMessage(code, msg) {
    const detail = String(msg || '').trim()
    switch (Number(code)) {
        case 7001: return '官方源授权已过期，请稍后重试或切换更新源'
        case 7002: return '官方源校验失败，请稍后重试或切换更新源'
        case 7003: return '官方源今日下载次数已达上限，请明天再试'
        case 7004: return '当前官方源与资源不匹配，请切换更新源'
        case 7005: return '官方源已被封禁，请联系官方售后'
        case 8001: return '当前平台 / 通道下暂无可用版本'
        case 8002: return '系统参数错误'
        case 8003: return '架构参数错误'
        case 8004: return '更新通道参数错误'
        case 9001: return '仅限 Hydrogen Music 官方客户端使用官方源'
        case 1001: return '请求参数不正确'
        default:
            return detail ? `官方源返回错误（${code}）：${detail}` : `官方源返回错误（${code}）`
    }
}

/** 当前系统对应的资源平台参数尝试顺序（先精确平台+架构，再回退仅平台） */
function platformAttempts(platform = process.platform, arch = process.arch) {
    const normalizedArch = arch === 'arm64' ? 'arm64' : arch === 'ia32' ? '386' : 'amd64'
    switch (platform) {
        case 'win32':
            return [{ os: 'windows', arch: normalizedArch }, { os: 'windows' }]
        case 'darwin':
            return [{ os: 'darwin', arch: arch === 'arm64' ? 'arm64' : 'amd64' }, { os: 'darwin' }]
        case 'linux':
            return [{ os: 'linux', arch: normalizedArch }, { os: 'linux' }]
        case 'android':
            return [{ os: 'android', arch: normalizedArch }, { os: 'android' }]
        default:
            return [{}]
    }
}

function buildSignedHeaders({ cdk, reqPath, channel, os, arch }) {
    const ts = Math.floor(Date.now() / 1000)
    const appSecret = crypto.createHash('sha256').update(`${APP_SECRET_PREFIX}${cdk}`).digest('hex')
    const payload = `${MIRROR_CLIENT_APP_ID}|${ts}|${reqPath}|${channel}|${os}|${arch}`
    const sign = crypto.createHmac('sha256', appSecret).update(payload).digest('hex')
    return {
        Accept: 'application/json',
        'Accept-Encoding': 'identity',
        'User-Agent': 'Hydrogen-Music-Desktop-Updater',
        'X-HM-App': MIRROR_CLIENT_APP_ID,
        'X-HM-Ts': String(ts),
        'X-HM-Sign': sign,
    }
}

function requestMirrorJson(host, pathWithQuery, headers, timeoutMs = 8000) {
    return new Promise((resolve) => {
        let settled = false
        const done = (value) => {
            if (settled) return
            settled = true
            resolve(value)
        }
        let req
        try {
            req = https.request({
                hostname: host,
                port: 443,
                path: pathWithQuery,
                method: 'GET',
                headers,
                timeout: timeoutMs,
            }, (res) => {
                let body = ''
                res.setEncoding('utf8')
                res.on('data', (chunk) => {
                    // 响应体过大时直接中断，避免异常数据占用内存
                    if (body.length > 2 * 1024 * 1024) {
                        req.destroy()
                        done({ networkError: true })
                        return
                    }
                    body += chunk
                })
                res.on('end', () => {
                    try {
                        const json = JSON.parse(body)
                        if (!json || typeof json !== 'object') return done({ networkError: true })
                        done({ status: res.statusCode, json })
                    } catch {
                        done({ networkError: true })
                    }
                })
                res.on('error', () => done({ networkError: true }))
            })
            req.on('error', () => done({ networkError: true }))
            req.on('timeout', () => {
                try { req.destroy() } catch {}
                done({ networkError: true })
            })
            req.end()
        } catch {
            done({ networkError: true })
        }
    })
}

/**
 * 调用 Mirror酱 `/api/resources/{res_id}/latest`。
 * 返回值只包含业务结果；绝不返回包含 cdk 的请求地址。
 */
async function fetchLatestMirror({
    cdk = DEFAULT_CDK,
    channel = 'stable',
    platform = process.platform,
    arch = process.arch,
    hosts = MIRROR_HOSTS,
    timeoutMs = 8000,
} = {}) {
    const userCdk = String(cdk ?? '').trim()
    const attempts = platformAttempts(platform, arch)
    const reqPath = `/api/resources/${RESOURCE_ID}/latest`
    let lastError = null

    for (const host of hosts) {
        let hostReachable = false
        for (const platformParams of attempts) {
            const os = platformParams.os || ''
            const archParam = platformParams.arch || ''
            const query = new URLSearchParams({
                cdk: userCdk,
                channel,
                user_agent: MIRROR_USER_AGENT,
            })
            if (os) query.set('os', os)
            if (archParam) query.set('arch', archParam)

            const headers = buildSignedHeaders({
                cdk: userCdk,
                reqPath,
                channel,
                os,
                arch: archParam,
            })
            const response = await requestMirrorJson(host, `${reqPath}?${query.toString()}`, headers, timeoutMs)
            if (response.networkError) {
                lastError = { ok: false, code: 'NETWORK', message: '官方源连接失败，请稍后重试或切换更新源', noPlatform: false }
                break
            }

            hostReachable = true
            const json = response.json || {}
            const code = Number(json.code)
            const rawMsg = String(json.msg || '')
            if (code === 0 && json.data && typeof json.data === 'object') {
                const data = json.data
                const versionName = String(data.version_name || '').trim()
                const version = normalizeVersionName(versionName)
                const sha = String(data.sha256 || '').trim().toLowerCase()
                const digest = /^[a-f0-9]{64}$/.test(sha) ? `sha256:${sha}` : ''
                const url = String(data.url || '').trim()
                let trustedUrl = false
                try {
                    const parsed = new URL(url)
                    trustedUrl = parsed.protocol === 'https:'
                        && parsed.port === ''
                        && !parsed.username
                        && !parsed.password
                        && hosts.includes(parsed.hostname)
                } catch {}
                return {
                    ok: true,
                    host,
                    channel,
                    releaseChannel: String(data.channel || '').trim().toLowerCase(),
                    os,
                    arch: archParam,
                    versionName,
                    version,
                    releaseNote: String(data.release_note || ''),
                    // 只接受官方主机上的 https 下载地址；不合法时交由调用方回退其他更新源
                    url: trustedUrl ? url : '',
                    digest,
                    size: Number(data.filesize) || 0,
                    updateType: String(data.update_type || ''),
                }
            }

            if (code === 8001) {
                lastError = {
                    ok: false,
                    code,
                    rawMessage: rawMsg,
                    message: mirrorErrorMessage(code, rawMsg),
                    noPlatform: true,
                }
                // 同一主机下先尝试其它平台参数（精确架构 → 仅系统）
                continue
            }

            return {
                ok: false,
                code,
                rawMessage: rawMsg,
                message: mirrorErrorMessage(code, rawMsg),
                noPlatform: false,
                httpStatus: response.status,
            }
        }
        // 该主机返回了 8001（已确认可达但无对应平台包）时不再尝试备用主机
        if (hostReachable && lastError) return lastError
        // 主机不可达则继续尝试下一个主机
    }

    return lastError || {
        ok: false,
        code: 'NETWORK',
        message: '官方源连接失败，请稍后重试或切换更新源',
        noPlatform: false,
    }
}

module.exports = {
    DEFAULT_CDK,
    MIRROR_HOSTS,
    RESOURCE_ID,
    MIRROR_CLIENT_APP_ID,
    MIRROR_USER_AGENT,
    fetchLatestMirror,
    normalizeVersionName,
    mirrorErrorMessage,
    platformAttempts,
}
