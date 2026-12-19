# 📱 Hydrogen Music · Android（Flutter）

Hydrogen Music 的 Android 客户端，基于 Flutter 实现，使用纯 Dart 直连网易云音乐接口，不依赖本地 Node 网关，安装后可直接使用。

> **开源说明**：Android 客户端代码目前**暂未开源**，仅通过 [Hydrogen Music Releases](https://github.com/jinghuashang/Hydrogen-Music/releases) 分发 APK 安装包。

- **当前版本**：`v0.2.9 Preview 10057`（Android，预览版）
- **系统要求**：Android 6.0（API 21）及以上
- **包名**：`com.hydrogen.hydrogen_music`

---

## 🖼️ 界面预览

<div align="center">

| 首页 · 推荐歌手 | 搜索 | 我的 |
| :---: | :---: | :---: |
| <img src="img/android/01-home.png" alt="首页" width="100%" /> | <img src="img/android/06-search.png" alt="搜索" width="100%" /> | <img src="img/android/03-profile.png" alt="我的" width="100%" /> |

| 艺人主页 | 播放页 · 歌词 | 设置 |
| :---: | :---: | :---: |
| <img src="img/android/08-artist.png" alt="艺人主页" width="100%" /> | <img src="img/android/10-player.png" alt="播放页" width="100%" /> | <img src="img/android/04-settings.png" alt="设置" width="100%" /> |

| 消息 | 等级 | 粉丝 |
| :---: | :---: | :---: |
| <img src="img/android/11-messages.png" alt="消息" width="100%" /> | <img src="img/android/12-level.png" alt="等级" width="100%" /> | <img src="img/android/13-fans.png" alt="粉丝" width="100%" /> |

</div>

---

## ✨ 功能

- **首页与发现**：推荐歌单、新歌速递、新碟上架、推荐歌手、排行榜、每日推荐、私人 FM。
- **搜索**：单曲 / 歌单检索，支持输入防抖、热门搜索与热搜歌曲。
- **艺人主页**：封面头部、最新作品、粉丝/专辑/歌曲/MV 统计，音乐 / 专辑 / 简介 / 乐迷页签，支持关注与取消关注。
- **我的与社交**：红心歌单、个人歌单、最近播放、关注的艺人、用户个人主页、消息中心（私信 / 通知 / 评论 / @我）及私信文本回复。
- **播放与歌词**：基于 `just_audio` 与 `audio_service`，支持后台播放、系统媒体通知与蓝牙控制、完整滚动歌词、翻译及点击跳转、播放队列与多种循环模式、睡眠定时。
- **MV 播放**：歌曲详情页提供 MV 入口，Android 端通过 `video_player` 内嵌播放。
- **账号登录**：支持扫码、手机、邮箱、Cookie 与内嵌网页登录，凭据仅保存在本机。
- **视觉与交互**：沿用桌面端蓝灰渐变与直角细边风格，顶部标签切换采用同款 out-in 过渡动画。

---

## 📦 下载与安装

- **应用内更新**：默认使用官方源（`mirror.jinghuashang.cn`）加速下载，可在「设置 → 更新」切换正式版 / 预览版渠道。
- **GitHub Releases**：[下载页](https://github.com/jinghuashang/Hydrogen-Music/releases)

1. 下载对应版本的 `.apk` 安装（也可在应用内检查更新）。
2. 在系统设置中允许安装未知来源应用后完成安装。
3. 打开应用，在「我的 → 登录」中选择扫码、手机、邮箱、Cookie 或网页登录。

> 当前预览版（`v0.2.9 Preview 10057`）使用 Release 模式构建，沿用上一预览版的 Android Debug 签名，可从 Preview 10056 直接覆盖安装。

---

## ⚠️ 已知限制

- 匿名状态下部分版权或会员歌曲无法播放完整版，需登录后使用账号权限。
- 音源匹配仅覆盖酷我 / 酷狗，未集成桌面端的完整 UNM 多源调度。
- MV 使用网易云源，不包含 Bilibili 视频解析。
- 云盘支持浏览与播放（暂不支持上传）；一起听为基础房间版（创建/加入、共享歌单、心跳）。
- 暂不支持本地音乐扫描、音频下载、听歌识曲、桌面歌词与音效/倍速调节。

---

## 🔗 相关链接

- 主项目自述文件：[README.md](./README.md)
- 发布与下载：[GitHub Releases](https://github.com/jinghuashang/Hydrogen-Music/releases)

## 📜 免责声明

本项目仅用于个人学习与技术交流，请勿用于商业或侵权用途；音乐及视听内容版权归网易云音乐及各自版权方所有。
