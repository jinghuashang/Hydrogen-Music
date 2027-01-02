// Rust 独立发布，不读取 Electron 的 package.json 版本，也不安装 npm 依赖。
const { execFileSync } = require('node:child_process')
const { parseVersion, releaseTitle, tagName } = require('./version-info.cjs')

const metadata = JSON.parse(execFileSync('cargo', [
    'metadata', '--locked', '--no-deps', '--format-version', '1', '--manifest-path', 'native/Cargo.toml',
], { encoding: 'utf8' }))
const { version } = metadata.packages.find(pkg => pkg.name === 'hydrogen-music')
const parsed = parseVersion(version)
const tag = `rust-${tagName(version)}`
if (!Number.isSafeInteger(parsed?.preview) || parsed.preview < 1 || ![tag, '--check'].includes(process.argv[2])) {
    throw new Error(`请使用与 Rust 预览版本一致的标签：${tag}（构建号从 1 开始）`)
}
console.log(`title=${releaseTitle(version)}`)
console.log(`version=${version}`)
console.log(`base=${parsed.base}`)
console.log(`build=${parsed.preview}`)
