/**
 * 统一版本规则：
 * - 正式版：X.Y.Z            → 标签 vX.Y.Z，显示 vX.Y.Z
 * - 预览版：X.Y.Z-preview.N  → 标签 vX.Y.Z-preview.N，显示构建号补足五位，不改变 SemVer
 * 不再使用 0.2.6b 这类字母小版本。
 */
const VERSION_RE = /^(\d+)\.(\d+)\.(\d+)(?:-preview\.(\d+))?$/

function parseVersion(version) {
    const m = String(version || '').match(VERSION_RE)
    if (!m) return null
    return {
        major: Number(m[1]),
        minor: Number(m[2]),
        patch: Number(m[3]),
        preview: m[4] === undefined ? null : Number(m[4]),
        base: `${Number(m[1])}.${Number(m[2])}.${Number(m[3])}`,
    }
}

function isValidVersion(version) {
    return parseVersion(version) !== null
}

function displayVersion(version) {
    const p = parseVersion(version)
    if (!p) return `v${version}`
    return p.preview === null ? `v${p.base}` : `v${p.base} Preview ${String(p.preview).padStart(5, '0')}`
}

function releaseTitle(version) {
    return `Hydrogen Music ${displayVersion(version)}`
}

function tagName(version) {
    return `v${version}`
}

function isPreviewVersion(version) {
    const p = parseVersion(version)
    return !!p && p.preview !== null
}

/** 返回值：>0 表示 a 更新，<0 表示 b 更新，0 表示相同 */
function compareVersions(a, b) {
    const pa = parseVersion(a)
    const pb = parseVersion(b)
    if (!pa || !pb) return String(a).localeCompare(String(b))

    for (const key of ['major', 'minor', 'patch']) {
        if (pa[key] !== pb[key]) return pa[key] - pb[key]
    }
    if (pa.preview === null && pb.preview === null) return 0
    // 正式版高于同号预览版
    if (pa.preview === null) return 1
    if (pb.preview === null) return -1
    return pa.preview - pb.preview
}

module.exports = {
    parseVersion,
    isValidVersion,
    displayVersion,
    releaseTitle,
    tagName,
    isPreviewVersion,
    compareVersions,
}
