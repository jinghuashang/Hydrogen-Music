<script setup>
import { ref, computed, onActivated, onMounted } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router';
import { logout, getVipInfo, getUserLevel } from '../api/user'
import { noticeOpen, dialogOpen } from "../utils/dialog";
import { initSettings } from '../utils/initApp';
import { isLogin } from '../utils/authority';
import { useUserStore } from '../store/userStore';
import { usePlayerStore } from '../store/playerStore';
import { useOtherStore } from '../store/otherStore';
import { insertCustomFontStyle } from '../utils/setFont';
import FontSelect from '../components/FontSelect.vue';
import { normalizeLocalDirPath, localDirPathEquals } from '../utils/localPath'
import {
    isHydrogenWeb,
    isVercelDeployment,
    saveWebProfileIfSyncEnabled,
    clearWebProfileOnNas,
} from '../utils/webProfileNas'
import Selector from '../components/Selector.vue'

const isWebClient = isHydrogenWeb()

const router = useRouter()
const userStore = useUserStore()
const playerStore = usePlayerStore()
const otherStore = useOtherStore()

const vipInfo = ref(null)
const userLevel = ref(null)
const musicLevel = ref('standard')
const searchResultLimit = ref(10)
const musicLevelOptions = ref([
    {
        label: '标准',
        value: 'standard'
    },
    {
        label: '较高',
        value: 'higher'
    },
    {
        label: '极高',
        value: 'exhigh'
    },
    {
        label: '无损',
        value: 'lossless'
    },
    {
        label: 'Hi-Res',
        value: 'hires'
    },
])
const lyricSize = ref(20)
const tlyricSize = ref(13)
const rlyricSize = ref(12)
const lyricInterlude = ref(13)
const transitionMode = ref('smart')
const transitionModeOptions = [
    { label: '智能过渡', value: 'smart' },
    { label: '淡入淡出', value: 'fade' },
    { label: '无缝切歌', value: 'gapless' },
    { label: '关闭', value: 'off' },
]
const transitionDuration = ref(4)
const transitionOptions = [2, 3, 4, 5, 6, 8, 10].map(v => ({ label: v + ' 秒', value: v }))
const fadeInDuration = ref(0.4)
const fadeOutDuration = ref(0.2)
const fadeInOptions = [0.2, 0.3, 0.4, 0.6, 0.8, 1, 1.5, 2].map(v => ({ label: v + ' 秒', value: v }))
const fadeOutOptions = [0.1, 0.2, 0.3, 0.5, 0.8, 1].map(v => ({ label: v + ' 秒', value: v }))
const globalShortcuts = ref(false)
const quitApp = ref('minimize')
const quitAppOptions = ref([
    {
        label: '最小化至托盘',
        value: 'minimize'
    },
    {
        label: '直接退出',
        value: 'quit'
    }
])
const downloadFolder = ref(null)
const videoFolder = ref(null)
const localFolder = ref([])
const shortcutsList = ref(null)
const selectedShortcut = ref(null)
const newShortcut = ref([])
const shortcutCharacter = ['=', '-', '~', '@', '#', '$', '[', ']', ';', "'", ',', '.', '/', '!'];
// 功能区按键：Electron 加速键名与 KeyboardEvent.code 一致（PageUp/PageDown/Home/End/Insert/Delete）
const shortcutFunctionKeys = ['PageUp', 'PageDown', 'Home', 'End', 'Insert', 'Delete'];
const customFont = ref('')
const updateProxy = ref('')
const appVersion = ref('')
const isCheckingUpdate = ref(false)
const unblockEnabled = ref(false)
const autoUpdate = ref(true)
const updateSource = ref('official')
const updateSourceOptions = [
    { label: '官方源（Mirror酱）', value: 'official' },
    { label: 'GitHub 官方', value: 'github' },
    { label: 'GitHub 镜像加速', value: 'githubMirror' },
]
const updateChannel = ref('stable')
const updateChannelOptions = [
    { label: '正式版', value: 'stable' },
    { label: '预览版', value: 'preview' },
]
const autoMirror = ref(true)
const lyricCompletion = ref(false)
const githubMirror = ref('')
const logToFile = ref(false)
const logDir = ref('')
const isTestingMirror = ref(false)
const mirrorResults = ref([])
const syncProfileToNas = ref(false)
const downloadCover = ref(false)
const downloadInfo = ref(false)
const downloadLyric = ref(false)
const showNasSync = isWebClient && !isVercelDeployment()
/** 渲染进程用于文案：Linux/Web 下目录选择器或路径习惯与 Windows 不同 */
const isLinuxLikePath =
    typeof navigator !== 'undefined' &&
    /\b(Linux|X11|Wayland)\b/i.test(
        `${navigator.userAgent} ${navigator.platform || ''}`,
    )

if (isLogin()) {
    getVipInfo().then(result => {
        vipInfo.value = result.data
    })
    getUserLevel().then(result => {
        userLevel.value = result.data
    })
}
onMounted(async () => {
    appVersion.value = await windowApi.getAppVersion()
    loadDesktopLyricState()
})
onActivated(() => {
    loadDesktopLyricState()
    windowApi.getSettings().then(settings => {
        if (!settings) return
        musicLevel.value = settings.music.level
        searchResultLimit.value = settings.music.searchResultLimit || 10
        lyricSize.value = settings.music.lyricSize
        tlyricSize.value = settings.music.tlyricSize
        rlyricSize.value = settings.music.rlyricSize
        lyricInterlude.value = settings.music.lyricInterlude
        transitionMode.value = ['off', 'smart', 'fade', 'gapless'].includes(settings.music.transitionMode)
            ? settings.music.transitionMode
            : (settings.music.smartTransition !== false ? 'smart'
                : (settings.music.gaplessEnabled ? 'gapless' : (settings.music.fadeEnabled ? 'fade' : 'off')))
        transitionDuration.value = Number(settings.music.transitionDuration) || 4
        fadeInDuration.value = Number(settings.music.fadeInDuration) || 0.4
        fadeOutDuration.value = Number(settings.music.fadeOutDuration) || 0.2
        videoFolder.value = normalizeLocalDirPath(settings.local.videoFolder)
        downloadFolder.value = normalizeLocalDirPath(settings.local.downloadFolder)
        localFolder.value = Array.isArray(settings.local.localFolder)
            ? settings.local.localFolder
                  .map((x) => normalizeLocalDirPath(x))
                  .filter(Boolean)
            : []
        shortcutsList.value = settings.shortcuts
        globalShortcuts.value = settings.other.globalShortcuts
        quitApp.value = settings.other.quitApp
        customFont.value = settings.other.customFont
        updateProxy.value = settings.other.updateProxy || ''
        autoUpdate.value = settings.other.autoUpdate !== false
        updateSource.value = ['official', 'github', 'githubMirror'].includes(settings.other.updateSource)
            ? settings.other.updateSource
            : 'official'
        updateChannel.value = ['stable', 'preview'].includes(settings.other.updateChannel)
            ? settings.other.updateChannel
            : (/preview/i.test(String(appVersion.value || '')) ? 'preview' : 'stable')
        autoMirror.value = settings.other.autoMirror !== false
        githubMirror.value = settings.other.githubMirror || ''
        logToFile.value = settings.other.logToFile === true
        if (isWindowsClient && systemFonts.value.length === 0) {
            windowApi.getSystemFonts()
                .then((list) => {
                    if (Array.isArray(list)) systemFonts.value = list
                })
                .catch(() => {})
        }
        taskbarLyric.value = settings.other.taskbarLyric === true
        taskbarLyricSize.value = Number(settings.other.taskbarLyricSize) || 20
        taskbarLyricAlign.value = settings.other.taskbarLyricAlign || 'center'
        taskbarLyricColor.value = settings.other.taskbarLyricColor || ''
        taskbarLyricBackground.value = settings.other.taskbarLyricBackground || ''
        taskbarLyricBackgroundAlpha.value = Number(settings.other.taskbarLyricBackgroundAlpha ?? 100)
        taskbarLyricFontFamily.value = settings.other.taskbarLyricFontFamily || ''
        taskbarLyricFontWeight.value = settings.other.taskbarLyricFontWeight || 'bold'
        taskbarLyricItalic.value = settings.other.taskbarLyricItalic === true
        taskbarLyricLetterSpacing.value = Number(settings.other.taskbarLyricLetterSpacing ?? 0)
        taskbarLyricShadow.value = settings.other.taskbarLyricShadow !== false
        taskbarLyricStroke.value = settings.other.taskbarLyricStroke === true
        taskbarLyricStrokeColor.value = settings.other.taskbarLyricStrokeColor || '#ffffff'
        taskbarLyricStrokeWidth.value = Number(settings.other.taskbarLyricStrokeWidth ?? 2)
        desktopLyricSize.value = Number(settings.other.desktopLyricSize) || 32
        desktopLyricFontFamily.value = settings.other.desktopLyricFontFamily || ''
        desktopLyricFontWeight.value = settings.other.desktopLyricFontWeight || 'bold'
        desktopLyricColor.value = settings.other.desktopLyricColor || ''
        desktopLyricBackground.value = settings.other.desktopLyricBackground || ''
        desktopLyricBackgroundAlpha.value = Number(settings.other.desktopLyricBackgroundAlpha ?? 100)
        desktopLyricLetterSpacing.value = Number(settings.other.desktopLyricLetterSpacing) || 0
        desktopLyricShadow.value = settings.other.desktopLyricShadow !== false
        desktopLyricStroke.value = settings.other.desktopLyricStroke === true
        desktopLyricStrokeColor.value = settings.other.desktopLyricStrokeColor || '#ffffff'
        desktopLyricStrokeWidth.value = Number(settings.other.desktopLyricStrokeWidth) || 2
        desktopLyricKaraoke.value = settings.other.desktopLyricKaraoke !== false
        desktopLyricKaraokeColor.value = settings.other.desktopLyricKaraokeColor || '#31C27C'
        taskbarLyricKaraoke.value = settings.other.taskbarLyricKaraoke === true
        taskbarLyricKaraokeColor.value = settings.other.taskbarLyricKaraokeColor || '#e8384f'
        taskbarLyricGlowRadius.value = Number(settings.other.taskbarLyricGlowRadius ?? 8)
        taskbarLyricOffsetX.value = Number(settings.other.taskbarLyricOffsetX ?? 0)
        taskbarLyricOffsetY.value = Number(settings.other.taskbarLyricOffsetY ?? 0)
        if (logToFile.value) refreshLogDir()
        if(settings.unblock) {
            unblockEnabled.value = settings.unblock.enabled
        }
        syncProfileToNas.value = !!settings.local?.syncProfileToNas
        downloadCover.value = !!settings.local?.downloadCover
        downloadInfo.value = !!settings.local?.downloadInfo
        downloadLyric.value = !!settings.local?.downloadLyric
        const m = settings.music || {}
        if (Object.prototype.hasOwnProperty.call(m, 'coverBlur')) playerStore.coverBlur = !!m.coverBlur
        if (Object.prototype.hasOwnProperty.call(m, 'lyricBlur')) playerStore.lyricBlur = !!m.lyricBlur
        if (Object.prototype.hasOwnProperty.call(m, 'musicVideo')) playerStore.musicVideo = !!m.musicVideo
        if (Object.prototype.hasOwnProperty.call(m, 'lyricCompletion')) {
            lyricCompletion.value = !!m.lyricCompletion
            playerStore.lyricCompletion = lyricCompletion.value
        }
    })
})

const setAppSettings = async () => {
    let settings = {
        music: {
            level: musicLevel.value,
            searchResultLimit: searchResultLimit.value,
            lyricSize: lyricSize.value,
            tlyricSize: tlyricSize.value,
            rlyricSize: rlyricSize.value,
            lyricInterlude: lyricInterlude.value,
            transitionMode: transitionMode.value,
            transitionDuration: transitionDuration.value,
            fadeInDuration: fadeInDuration.value,
            fadeOutDuration: fadeOutDuration.value,
            coverBlur: playerStore.coverBlur,
            lyricBlur: playerStore.lyricBlur,
            musicVideo: playerStore.musicVideo,
            lyricCompletion: lyricCompletion.value,
        },
        local: {
            videoFolder: videoFolder.value,
            downloadFolder: downloadFolder.value,
            localFolder: localFolder.value,
            syncProfileToNas: syncProfileToNas.value,
            downloadCover: downloadCover.value,
            downloadInfo: downloadInfo.value,
            downloadLyric: downloadLyric.value,
        },
        shortcuts: shortcutsList.value,
        other: {
            globalShortcuts: globalShortcuts.value,
            quitApp: quitApp.value,
            customFont: customFont.value,
            updateProxy: updateProxy.value,
            autoUpdate: autoUpdate.value,
            updateSource: updateSource.value,
            updateChannel: updateChannel.value,
            autoMirror: autoMirror.value,
            githubMirror: githubMirror.value,
            logToFile: logToFile.value,
            taskbarLyric: taskbarLyric.value,
            taskbarLyricSize: taskbarLyricSize.value,
            taskbarLyricAlign: taskbarLyricAlign.value,
            taskbarLyricColor: taskbarLyricColor.value,
            taskbarLyricBackground: taskbarLyricBackground.value,
            taskbarLyricBackgroundAlpha: taskbarLyricBackgroundAlpha.value,
            taskbarLyricFontFamily: taskbarLyricFontFamily.value,
            taskbarLyricFontWeight: taskbarLyricFontWeight.value,
            taskbarLyricItalic: taskbarLyricItalic.value,
            taskbarLyricLetterSpacing: taskbarLyricLetterSpacing.value,
            taskbarLyricShadow: taskbarLyricShadow.value,
            taskbarLyricStroke: taskbarLyricStroke.value,
            taskbarLyricStrokeColor: taskbarLyricStrokeColor.value,
            taskbarLyricStrokeWidth: taskbarLyricStrokeWidth.value,
            desktopLyricSize: Number(desktopLyricSize.value) || 32,
            desktopLyricFontFamily: desktopLyricFontFamily.value,
            desktopLyricFontWeight: desktopLyricFontWeight.value,
            desktopLyricColor: desktopLyricColor.value,
            desktopLyricBackground: desktopLyricBackground.value,
            desktopLyricBackgroundAlpha: Number(desktopLyricBackgroundAlpha.value) || 100,
            desktopLyricLetterSpacing: Number(desktopLyricLetterSpacing.value) || 0,
            desktopLyricShadow: desktopLyricShadow.value,
            desktopLyricStroke: desktopLyricStroke.value,
            desktopLyricStrokeColor: desktopLyricStrokeColor.value,
            desktopLyricStrokeWidth: Number(desktopLyricStrokeWidth.value) || 2,
            desktopLyricKaraoke: desktopLyricKaraoke.value,
            desktopLyricKaraokeColor: desktopLyricKaraokeColor.value,
            taskbarLyricKaraoke: taskbarLyricKaraoke.value,
            taskbarLyricKaraokeColor: taskbarLyricKaraokeColor.value,
            taskbarLyricGlowRadius: taskbarLyricGlowRadius.value,
            taskbarLyricOffsetX: taskbarLyricOffsetX.value,
            taskbarLyricOffsetY: taskbarLyricOffsetY.value,
        },
        unblock: {
            enabled: unblockEnabled.value,
        },
    }
    const sent = windowApi.setSettings(JSON.stringify(settings))
    if (sent && typeof sent.then === 'function') await sent
    refreshTransitionSettings(settings)
}

/** Web：将当前表单写入网关 settings.json 并回灌 Pinia，便于多浏览器立即一致 */
const persistWebSettingsFromForm = async () => {
    if (!isWebClient) return
    try {
        await setAppSettings()
        await initSettings()
    } catch (_) {}
}

onBeforeRouteLeave((to, from, next) => {
    next()
    noticeOpen("设置已保存", 2)
    const withTimeout = (p, ms = 3000) =>
        Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error('timeout')), ms))])
    withTimeout(setAppSettings())
        .then(() => withTimeout(initSettings()))
        .then(() => {
            if (isWebClient && syncProfileToNas.value) {
                return saveWebProfileIfSyncEnabled()
            }
        })
        .catch(e => console.warn('[Settings] 离开设置页保存失败', e))
})

const routerChange = () => {
    if (window.history.length > 1) {
        router.back()
    } else {
        router.push('/')
    }
}

function applyLocalFolderPath(type, raw) {
    const p = normalizeLocalDirPath(raw)
    if (!p) return
    if (type === 'download') downloadFolder.value = p
    else if (type === 'video') videoFolder.value = p
    else if (type === 'local') {
        if (!localFolder.value.some((x) => localDirPathEquals(x, p))) localFolder.value.push(p)
    }
    if (isWebClient) void persistWebSettingsFromForm()
}

const selectFolder = (type) => {
    windowApi.openFile().then((picked) => {
        if (picked) applyLocalFolderPath(type, picked)
    })
}

/** Linux/Wayland 或无法弹出系统选目录时，可粘贴绝对路径（与 Web 版行为一致） */
const manualInputFolder = (type) => {
    const def =
        type === 'download'
            ? downloadFolder.value || ''
            : type === 'video'
              ? videoFolder.value || ''
              : ''
    const hint = isLinuxLikePath
        ? '请输入绝对路径（示例：/home/用户名/Music 或 /mnt/nas/music）'
        : '请输入绝对路径（Windows 示例：D:\\\\Music；也可复制资源管理器地址栏路径）'
    const v = window.prompt(hint, def || '')
    if (v) applyLocalFolderPath(type, v)
}
const deleteLocalFolder = (index) => {
    localFolder.value.splice(index, 1)
    if (isWebClient) void persistWebSettingsFromForm()
}

const formatShortcutName = (name) => {
    // 按 + 分段映射，避免 replace('Up') 之类误伤 'PgUp' / 'PageUp' 等含关键字的键名
    const partNames = {
        Up: '↑', Down: '↓', Right: '→', Left: '←',
        PageUp: 'PgUp', PageDown: 'PgDn', Space: '空格',
        CommandOrControl: 'Ctrl', Control: 'Ctrl',
    }
    return name.split('+').map(part => partNames[part] ?? part.replace('Numpad', '').replace('num', '')).join(' + ')
}
const changeShortcut = (id, type) => {
    selectedShortcut.value = {
        id: id,
        type: type
    }
    windowApi.unregisterShortcuts()
}
/**
 * author: yesplaymusic
 */
const updateShortcut = () => {
    let shortcut = [];
    newShortcut.value.map(e => {
        if (e.keyCode >= 65 && e.keyCode <= 90) {
            shortcut.push(e.code.replace('Key', ''));
        } else if (['Control', 'Shift', 'Alt'].includes(e.key)) {
            shortcut.push(e.key);
        } else if (e.keyCode >= 48 && e.keyCode <= 57) {
            shortcut.push(e.code.replace('Digit', ''));
        } else if (e.keyCode >= 96 && e.keyCode <= 105) {
            shortcut.push(e.code.replace('Numpad', 'num'));
        } else if (e.keyCode >= 112 && e.keyCode <= 123) {
            shortcut.push(e.code);
        } else if (['ArrowRight', 'ArrowLeft', 'ArrowUp', 'ArrowDown'].includes(e.key)) {
            shortcut.push(e.code.replace('Arrow', ''));
        } else if (shortcutFunctionKeys.includes(e.key)) {
            shortcut.push(e.code);
        } else if (shortcutCharacter.includes(e.key)) {
            shortcut.push(e.key);
        }
    });
    const sortTable = {
        Control: 1,
        Shift: 2,
        Alt: 3
    };
    shortcut = shortcut.sort((a, b) => {
        if (!sortTable[a] || !sortTable[b]) return 0;
        if (sortTable[a] - sortTable[b] <= -1) {
            return -1;
        } else if (sortTable[a] - sortTable[b] >= 1) {
            return 1;
        } else {
            return 0;
        }
    });
    shortcut = shortcut.join('+');
    return shortcut;
}
const inputShortcut = (k) => {
    if (!selectedShortcut.value) return
    // 录制期间阻止默认行为，避免 PageUp/PageDown、方向键滚动页面
    k.preventDefault()
    if (newShortcut.value.find(nk => nk.keyCode === k.keyCode)) return;
    else newShortcut.value.push(k)
    if ((k.keyCode >= 65 && k.keyCode <= 90) || (k.keyCode >= 48 && k.keyCode <= 57) || (k.keyCode >= 96 && k.keyCode <= 105) || (k.keyCode >= 112 && k.keyCode <= 123) || ['ArrowRight', 'ArrowLeft', 'ArrowUp', 'ArrowDown'].includes(k.key) || shortcutFunctionKeys.includes(k.key) || shortcutCharacter.includes(k.key)) {
        if (selectedShortcut.value.type) shortcutsList.value.find(sc => (sc.id == selectedShortcut.value.id)).globalShortcut = updateShortcut()
        else shortcutsList.value.find(sc => (sc.id == selectedShortcut.value.id)).shortcut = updateShortcut()
        newShortcut.value = []
        if (isWebClient) void persistWebSettingsFromForm()
    }
}
const setDefaultShortcuts = () => {
    shortcutsList.value = [{ id: 'play', name: '播放/暂停', shortcut: 'CommandOrControl+P', globalShortcut: 'CommandOrControl+Alt+P', }, { id: 'last', name: '上一首', shortcut: 'CommandOrControl+Left', globalShortcut: 'CommandOrControl+Alt+Left', }, { id: 'next', name: '下一首', shortcut: 'CommandOrControl+Right', globalShortcut: 'CommandOrControl+Alt+Right', }, { id: 'volumeUp', name: '增加音量', shortcut: 'CommandOrControl+Up', globalShortcut: 'CommandOrControl+Alt+Up', }, { id: 'volumeDown', name: '减少音量', shortcut: 'CommandOrControl+Down', globalShortcut: 'CommandOrControl+Alt+Down', }, { id: 'processForward', name: '快进(3s)', shortcut: 'CommandOrControl+]', globalShortcut: 'CommandOrControl+Alt+]' }, { id: 'processBack', name: '后退(3s)', shortcut: 'CommandOrControl+[', globalShortcut: 'CommandOrControl+Alt+[' },]
    if (isWebClient) void persistWebSettingsFromForm()
}
const clearMusicVideo = () => {
    windowApi.clearUnusedVideo().then(result => {
        if (result == 'noSavePath') {
            noticeOpen('请先在设置中设置音乐视频缓存目录', 2)
            return
        }
        else if (result) noticeOpen('清除完毕', 3)
        else noticeOpen('删除失败', 3)
    })
}
const setMusicVideo = () => {
    if (!playerStore.musicVideo)
        dialogOpen('确定开启', '开启后此功能会消耗一定性能且可能造成卡顿，确定开启吗？', openMusicVideo)
    else
        openMusicVideo(true)
}
const openMusicVideo = async (flag) => {
    if (flag)
        playerStore.musicVideo = !playerStore.musicVideo
    if (flag) await persistWebSettingsFromForm()
}
const setCoverBlur = () => {
    if (!playerStore.coverBlur)
        dialogOpen('确定开启', '开启后此功能会消耗一定性能且可能造成卡顿，确定开启吗？', openCoverBlur)
    else
        openCoverBlur(true)
}
const openCoverBlur = async (flag) => {
    if (flag) playerStore.coverBlur = !playerStore.coverBlur
    if (flag) await persistWebSettingsFromForm()
}
const setLyricBlur = () => {
    if (!playerStore.lyricBlur)
        dialogOpen('确定开启', '开启后此功能会消耗一定性能且可能造成卡顿，确定开启吗？', openLyricBlur)
    else
        openLyricBlur(true)
}
const openLyricBlur = async (flag) => {
    if (flag) playerStore.lyricBlur = !playerStore.lyricBlur
    if (flag) await persistWebSettingsFromForm()
}
const setLyricCompletion = async () => {
    lyricCompletion.value = !lyricCompletion.value
    playerStore.lyricCompletion = lyricCompletion.value
    await setAppSettings()
    if (isWebClient) await persistWebSettingsFromForm()
}
// 桌面歌词（独立窗口，主进程管理状态）
const desktopLyricEnabled = ref(false)
const desktopLyricLocked = ref(false)
const desktopLyricSize = ref(32)
const desktopLyricFontFamily = ref('')
const desktopLyricFontWeight = ref('bold')
const desktopLyricColor = ref('')
const desktopLyricBackground = ref('')
const desktopLyricBackgroundAlpha = ref(100)
const desktopLyricLetterSpacing = ref(0)
const desktopLyricShadow = ref(true)
const desktopLyricStroke = ref(false)
const desktopLyricStrokeColor = ref('#ffffff')
const desktopLyricStrokeWidth = ref(2)
const desktopLyricKaraoke = ref(true)
const desktopLyricKaraokeColor = ref('#31C27C')
const loadDesktopLyricState = async () => {
    if (!windowApi?.getDesktopLyricState) return
    try {
        const state = await windowApi.getDesktopLyricState()
        desktopLyricEnabled.value = !!state?.enabled
        desktopLyricLocked.value = !!state?.locked
    } catch (_) {}
}
const toggleDesktopLyric = () => {
    if (!windowApi?.toggleDesktopLyric) return
    windowApi.toggleDesktopLyric()
    // 回读主进程真实状态：本地乐观取反会与异步 close() 后的 store 值错位
    setTimeout(loadDesktopLyricState, 400)
}
const persistDesktopLyricStyle = async () => {
    await setAppSettings()
    if (isWebClient) await persistWebSettingsFromForm()
}
const toggleDesktopLyricShadow = () => {
    desktopLyricShadow.value = !desktopLyricShadow.value
    persistDesktopLyricStyle()
}
const toggleDesktopLyricStroke = () => {
    desktopLyricStroke.value = !desktopLyricStroke.value
    persistDesktopLyricStyle()
}
const toggleDesktopLyricKaraoke = () => {
    desktopLyricKaraoke.value = !desktopLyricKaraoke.value
    persistDesktopLyricStyle()
}
const toggleDesktopLyricLock = () => {
    if (!windowApi?.setDesktopLyricLock) return
    desktopLyricLocked.value = !desktopLyricLocked.value
    windowApi.setDesktopLyricLock(desktopLyricLocked.value)
}

// 任务栏歌词（仅 Windows 客户端有实现）
const taskbarLyric = ref(false)
const taskbarLyricSize = ref(20)
const taskbarLyricAlign = ref('center')
const taskbarLyricColor = ref('')
const taskbarLyricBackground = ref('')
const taskbarLyricBackgroundAlpha = ref(100)
const taskbarLyricFontFamily = ref('')
const taskbarLyricFontWeight = ref('bold')
const taskbarLyricItalic = ref(false)
const taskbarLyricLetterSpacing = ref(0)
const taskbarLyricShadow = ref(true)
const taskbarLyricStroke = ref(false)
const taskbarLyricStrokeColor = ref('#ffffff')
const taskbarLyricStrokeWidth = ref(2)
const taskbarLyricKaraoke = ref(false)
const taskbarLyricKaraokeColor = ref('#e8384f')
const taskbarLyricGlowRadius = ref(8)
const taskbarLyricOffsetX = ref(0)
const taskbarLyricOffsetY = ref(0)
const taskbarLyricAlignOptions = ref([
    { label: '左侧', value: 'left' },
    { label: '居中', value: 'center' },
    { label: '右侧', value: 'right' },
])
const systemFonts = ref([])
const taskbarFontWeightOptions = ref([
    { label: '粗体', value: 'bold' },
    { label: '中等', value: '500' },
    { label: '常规', value: 'normal' },
])
const isWindowsClient = typeof windowApi !== 'undefined' && windowApi.platform === 'win32'
// 空字符串表示「自动」/「透明」，与主进程侧的语义一致
const taskbarLyricAutoColor = computed(() => !taskbarLyricColor.value)
const taskbarLyricHasBackground = computed(() => !!taskbarLyricBackground.value)
const setTaskbarLyric = async () => {
    taskbarLyric.value = !taskbarLyric.value
    await setAppSettings()
    if (isWebClient) await persistWebSettingsFromForm()
}
const persistTaskbarLyricStyle = async () => {
    await setAppSettings()
    if (isWebClient) await persistWebSettingsFromForm()
}
const toggleTaskbarLyricAutoColor = () => {
    taskbarLyricColor.value = taskbarLyricColor.value ? '' : '#141414'
    persistTaskbarLyricStyle()
}
const toggleTaskbarLyricBackground = () => {
    taskbarLyricBackground.value = taskbarLyricBackground.value ? '' : '#1c1c1c'
    persistTaskbarLyricStyle()
}
const toggleTaskbarLyricItalic = () => {
    taskbarLyricItalic.value = !taskbarLyricItalic.value
    persistTaskbarLyricStyle()
}
const toggleTaskbarLyricShadow = () => {
    taskbarLyricShadow.value = !taskbarLyricShadow.value
    persistTaskbarLyricStyle()
}
const toggleTaskbarLyricStroke = () => {
    taskbarLyricStroke.value = !taskbarLyricStroke.value
    persistTaskbarLyricStyle()
}
const toggleTaskbarLyricKaraoke = () => {
    taskbarLyricKaraoke.value = !taskbarLyricKaraoke.value
    persistTaskbarLyricStyle()
}
const userLogout = () => {
    if (isLogin()) {
        logout().then(async (result) => {
            if (result.code == 200) {
                if (isWebClient) {
                    try {
                        const s = await windowApi.getSettings()
                        if (s?.local?.syncProfileToNas) await clearWebProfileOnNas()
                    } catch (_) {}
                }
                window.localStorage.clear()
                userStore.user = null
                userStore.biliUser = null
                router.push('/')
                noticeOpen("已退出账号", 2)
            }
            else noticeOpen("退出登录失败", 2)
        })
    } else noticeOpen("您已退出账号", 2)
}
const save = async () => {
    selectedShortcut.value = null
    await setAppSettings()
    await initSettings()
    if (isWebClient && syncProfileToNas.value) {
        try {
            await saveWebProfileIfSyncEnabled()
        } catch (_) {}
    }
    noticeOpen("设置已保存", 2)
}
const toGithub = () => {
    windowApi.toRegister("https://github.com/Kaidesuyo/Hydrogen-Music")
}
const toggleSyncProfileToNas = async () => {
    syncProfileToNas.value = !syncProfileToNas.value
    if (!isWebClient) return
    try {
        await setAppSettings()
        if (syncProfileToNas.value) await saveWebProfileIfSyncEnabled()
    } catch (e) {
        console.warn('[Settings] 同步开关保存失败', e)
    }
}
const toJinghuaGithub = () => {
    windowApi.toRegister("https://github.com/jinghuashang/Hydrogen-Music")
}
const checkForUpdate = async () => {
    if (isCheckingUpdate.value) return
    isCheckingUpdate.value = true
    try {
        const result = await windowApi.manualCheckUpdate()
        if (result.hasUpdate) {
            otherStore.toUpdate = true
            otherStore.newVersion = result.version
            otherStore.updateDownloadUrl = result.downloadUrl
            otherStore.updateIsWindows = result.isWindows
            otherStore.releaseBody = result.releaseBody || ''
        } else {
            noticeOpen(result.error || '当前已是最新版本', 2)
        }
    } catch (e) {
        noticeOpen('检查更新失败', 2)
    } finally {
        isCheckingUpdate.value = false
    }
}

const setCustomFont = () => {
    insertCustomFontStyle(customFont.value)
    if (isWebClient) void persistWebSettingsFromForm()
}

const toggleGlobalShortcuts = async () => {
    globalShortcuts.value = !globalShortcuts.value
    await persistWebSettingsFromForm()
}
const toggleUnblock = () => {
    unblockEnabled.value = !unblockEnabled.value
    setAppSettings()
    noticeOpen(unblockEnabled.value ? '解锁灰色歌曲已开启' : '解锁灰色歌曲已关闭', 1)
}

const refreshLogDir = async () => {
    try {
        logDir.value = (await windowApi.getLogDir?.()) || ''
    } catch (_) {
        logDir.value = ''
    }
}
const toggleLogToFile = async () => {
    logToFile.value = !logToFile.value
    await setAppSettings()
    if (logToFile.value) await refreshLogDir()
    else logDir.value = ''
    noticeOpen(logToFile.value ? '日志落盘已开启' : '日志落盘已关闭', 1)
}
const openLogDir = () => {
    if (typeof windowApi.openLogDir === 'function') return windowApi.openLogDir()
    if (logDir.value) windowApi.openLocalFolder(logDir.value)
}

const testMirrors = async () => {
    if (isTestingMirror.value) return
    isTestingMirror.value = true
    mirrorResults.value = []
    
    try {
        const mirrors = await windowApi.getGithubMirrors()
        const results = await Promise.all(
            mirrors.map(async (mirror) => {
                const result = await windowApi.testMirrorLatency(mirror.url)
                return {
                    ...mirror,
                    latency: result.latency,
                    success: result.success
                }
            })
        )
        mirrorResults.value = results.filter(r => r.success).sort((a, b) => a.latency - b.latency)
        
        if (mirrorResults.value.length > 0) {
            noticeOpen(`最快镜像站: ${mirrorResults.value[0].name} (${mirrorResults.value[0].latency}ms)`, 3)
        } else {
            noticeOpen('所有镜像站测试失败', 3)
        }
    } catch (e) {
        noticeOpen('测试镜像站失败', 3)
    } finally {
        isTestingMirror.value = false
    }
}
</script>

<template>
    <div class="settings-page" @click="selectedShortcut = null">
        <div class="view-control">
            <svg t="1669039513804" @click="routerChange()" class="router-last" viewBox="0 0 1024 1024" version="1.1"
                xmlns="http://www.w3.org/2000/svg" p-id="1053" width="200" height="200">
                <path d="M716.608 1010.112L218.88 512.384 717.376 13.888l45.248 45.248-453.248 453.248 452.48 452.48z"
                    p-id="1054"></path>
            </svg>
            <span class="setting-title">设置(离开页面以保存设置或
                <span class="save" @click="save()">点击</span>
                保存)
            </span>
        </div>
        <div class="settings-container">
            <h1 class="settings-title">设置</h1>
            <div class="settings-user-info" v-if="isLogin() && userStore.user">
                <div class="user">
                    <div class="user-head">
                        <img :src="userStore.user.avatarUrl + '?param=300y300'" alt="">
                    </div>
                    <div class="user-info">
                        <div class="user-name">{{ userStore.user.nickname }}</div>
                        <div class="user-level" v-if="userLevel">
                            <span class="level-badge">Lv.{{ userLevel.level }}</span>
                            <div class="level-progress">
                                <div class="level-progress-bar" :style="{ width: (userLevel.progress * 100) + '%' }"></div>
                            </div>
                        </div>
                        <div class="user-vip" v-if="vipInfo && userStore.user.vipType != 0">
                            <img :src="vipInfo.redVipDynamicIconUrl" alt="">
                            <div class="vip-text">
                                <span class="vip-label">{{ vipInfo.redplus ? '黑胶 VIP+' : '黑胶 VIP' }}</span>
                                <span class="vip-expire" v-if="vipInfo.expireTime">到期: {{ new Date(vipInfo.expireTime).toLocaleDateString() }}</span>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="logout" @click="userLogout()">
                    <span>退出</span>
                </div>
            </div>
            <div class="settings">
                <div class="settings-item">
                    <h2 class="item-title">音乐</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option">
                            <div class="option-name">音质选择</div>
                            <div class="option-operation">
                                <Selector v-model="musicLevel" :options="musicLevelOptions" @update:modelValue="persistWebSettingsFromForm"></Selector>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">搜索栏显示歌曲数量</div>
                            <div class="option-operation">
                                <input v-model.number="searchResultLimit" name="searchResultLimit" type="number" min="1" max="20" @change="persistWebSettingsFromForm">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启背景封面模糊</div>
                            <div class="option-operation">
                                <div class="toggle" @click="setCoverBlur()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': playerStore.coverBlur }">
                                        {{ playerStore.coverBlur ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="playerStore.coverBlur"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启歌词模糊</div>
                            <div class="option-operation">
                                <div class="toggle" @click="setLyricBlur()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': playerStore.lyricBlur }">
                                        {{ playerStore.lyricBlur ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="playerStore.lyricBlur"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启歌词补全计划</div>
                            <div class="option-operation">
                                <div class="toggle" @click="setLyricCompletion()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': lyricCompletion }">
                                        {{ lyricCompletion ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="lyricCompletion"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">歌词字体大小</div>
                            <div class="option-operation">
                                <input v-model="lyricSize" name="lyricSize" @change="persistWebSettingsFromForm">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">歌词翻译字体大小</div>
                            <div class="option-operation">
                                <input v-model="tlyricSize" name="tlyricSize" @change="persistWebSettingsFromForm">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">罗马歌词字体大小</div>
                            <div class="option-operation">
                                <input v-model="rlyricSize" name="rlyricSize" @change="persistWebSettingsFromForm">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">歌词间奏等待时间(单位：秒)</div>
                            <div class="option-operation">
                                <input v-model="lyricInterlude" name="lyricInterlude" @change="persistWebSettingsFromForm">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">切歌过渡模式</div>
                            <div class="option-operation">
                                <Selector v-model="transitionMode" :options="transitionModeOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="transitionMode === 'smart'">
                            <div class="option-name">过渡时长</div>
                            <div class="option-operation">
                                <Selector v-model="transitionDuration" :options="transitionOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="transitionMode === 'fade'">
                            <div class="option-name">淡入时长</div>
                            <div class="option-operation">
                                <Selector v-model="fadeInDuration" :options="fadeInOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="transitionMode === 'fade'">
                            <div class="option-name">淡出时长</div>
                            <div class="option-operation">
                                <Selector v-model="fadeOutDuration" :options="fadeOutOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启音乐视频功能</div>
                            <div class="option-operation">
                                <div class="toggle" @click="setMusicVideo()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': playerStore.musicVideo }">
                                        {{ playerStore.musicVideo ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="playerStore.musicVideo"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="playerStore.musicVideo">
                            <div class="option-name">删除所有未被使用的音乐视频</div>
                            <div class="option-operation">
                                <div class="button" @click="clearMusicVideo()">清除</div>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="settings-item">
                    <h2 class="item-title">桌面歌词</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option">
                            <div class="option-name">桌面歌词</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleDesktopLyric()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': desktopLyricEnabled }">
                                        {{ desktopLyricEnabled ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="desktopLyricEnabled"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">歌词字号</div>
                            <div class="option-operation">
                                <input v-model.number="desktopLyricSize" type="number" min="16" max="64"
                                    @change="persistDesktopLyricStyle()">
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">字体</div>
                            <div class="option-operation">
                                <FontSelect v-model="desktopLyricFontFamily" :fonts="systemFonts"
                                    placeholder="内置（思源黑体）" @update:modelValue="persistDesktopLyricStyle()">
                                </FontSelect>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">字重</div>
                            <div class="option-operation">
                                <Selector v-model="desktopLyricFontWeight" :options="taskbarFontWeightOptions"
                                    @update:modelValue="persistDesktopLyricStyle()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">文字颜色</div>
                            <div class="option-operation taskbar-color-operation">
                                <input v-model="desktopLyricColor" type="color" @change="persistDesktopLyricStyle()">
                                <div class="button" @click="desktopLyricColor = desktopLyricColor ? '' : '#ffffff'; persistDesktopLyricStyle()">自动</div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">背景</div>
                            <div class="option-operation taskbar-color-operation">
                                <input v-model="desktopLyricBackground" type="color" @change="persistDesktopLyricStyle()">
                                <div class="button" @click="desktopLyricBackground = desktopLyricBackground ? '' : '#141414'; persistDesktopLyricStyle()">无背景</div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">背景透明度</div>
                            <div class="option-operation">
                                <input v-model.number="desktopLyricBackgroundAlpha" type="number" min="0" max="100"
                                    @change="persistDesktopLyricStyle()">
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">字间距</div>
                            <div class="option-operation">
                                <input v-model.number="desktopLyricLetterSpacing" type="number" min="-2" max="8" step="0.5"
                                    @change="persistDesktopLyricStyle()">
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">阴影</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleDesktopLyricShadow()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': desktopLyricShadow }">
                                        {{ desktopLyricShadow ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="desktopLyricShadow"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">描边</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleDesktopLyricStroke()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': desktopLyricStroke }">
                                        {{ desktopLyricStroke ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="desktopLyricStroke"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled && desktopLyricStroke">
                            <div class="option-name">描边颜色 / 宽度</div>
                            <div class="option-operation taskbar-color-operation">
                                <input v-model="desktopLyricStrokeColor" type="color" @change="persistDesktopLyricStyle()">
                                <input v-model.number="desktopLyricStrokeWidth" type="number" min="0" max="6" step="0.5"
                                    @change="persistDesktopLyricStyle()">
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">卡拉OK</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleDesktopLyricKaraoke()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': desktopLyricKaraoke }">
                                        {{ desktopLyricKaraoke ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="desktopLyricKaraoke"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled && desktopLyricKaraoke">
                            <div class="option-name">卡拉OK 颜色</div>
                            <div class="option-operation taskbar-color-operation">
                                <input v-model="desktopLyricKaraokeColor" type="color" @change="persistDesktopLyricStyle()">
                            </div>
                        </div>
                        <div class="option" v-if="desktopLyricEnabled">
                            <div class="option-name">锁定歌词窗口（鼠标穿透）</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleDesktopLyricLock()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': desktopLyricLocked }">
                                        {{ desktopLyricLocked ? '已锁定' : '未锁定' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="desktopLyricLocked"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="settings-item" v-if="isWindowsClient">
                    <h2 class="item-title">任务栏</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option">
                            <div class="option-name">任务栏歌词</div>
                            <div class="option-operation">
                                <div class="toggle" @click="setTaskbarLyric()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyric }">
                                        {{ taskbarLyric ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="taskbarLyric"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <template v-if="taskbarLyric || desktopLyricEnabled">
                            <div class="option">
                                <div class="option-name">歌词字号</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricSize" name="taskbarLyricSize" type="number" min="10"
                                        max="40" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">文字颜色</div>
                                <div class="option-operation taskbar-color-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricAutoColor()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricAutoColor }">
                                            {{ taskbarLyricAutoColor ? '自动' : '自定义' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricAutoColor"></div>
                                        </Transition>
                                    </div>
                                    <input v-if="!taskbarLyricAutoColor" class="color-input" type="color"
                                        v-model="taskbarLyricColor" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">背景色</div>
                                <div class="option-operation taskbar-color-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricBackground()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricHasBackground }">
                                            {{ taskbarLyricHasBackground ? '已开启' : '透明' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricHasBackground"></div>
                                        </Transition>
                                    </div>
                                    <input v-if="taskbarLyricHasBackground" class="color-input" type="color"
                                        v-model="taskbarLyricBackground" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">显示位置</div>
                                <div class="option-operation">
                                    <Selector v-model="taskbarLyricAlign" :options="taskbarLyricAlignOptions"
                                        @update:modelValue="persistTaskbarLyricStyle()"></Selector>
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">字体</div>
                                <div class="option-operation">
                                    <FontSelect v-model="taskbarLyricFontFamily" :fonts="systemFonts"
                                        placeholder="内置（思源黑体）" @update:modelValue="persistTaskbarLyricStyle()">
                                    </FontSelect>
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">字体样式</div>
                                <div class="option-operation">
                                    <Selector v-model="taskbarLyricFontWeight" :options="taskbarFontWeightOptions"
                                        @update:modelValue="persistTaskbarLyricStyle()"></Selector>
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">斜体</div>
                                <div class="option-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricItalic()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricItalic }">
                                            {{ taskbarLyricItalic ? '已开启' : '已关闭' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricItalic"></div>
                                        </Transition>
                                    </div>
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">字间距(px)</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricLetterSpacing" name="taskbarLyricLetterSpacing" type="number"
                                        min="-5" max="20" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">文字阴影</div>
                                <div class="option-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricShadow()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricShadow }">
                                            {{ taskbarLyricShadow ? '已开启' : '已关闭' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricShadow"></div>
                                        </Transition>
                                    </div>
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">文字描边</div>
                                <div class="option-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricStroke()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricStroke }">
                                            {{ taskbarLyricStroke ? '已开启' : '已关闭' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricStroke"></div>
                                        </Transition>
                                    </div>
                                </div>
                            </div>
                            <template v-if="taskbarLyricStroke">
                                <div class="option">
                                    <div class="option-name">描边颜色</div>
                                    <div class="option-operation taskbar-color-operation">
                                        <input class="color-input" type="color" v-model="taskbarLyricStrokeColor"
                                            @change="persistTaskbarLyricStyle()">
                                    </div>
                                </div>
                                <div class="option">
                                    <div class="option-name">描边宽度(px)</div>
                                    <div class="option-operation">
                                        <input v-model.number="taskbarLyricStrokeWidth" name="taskbarLyricStrokeWidth"
                                            type="number" min="0" max="6" step="0.5" @change="persistTaskbarLyricStyle()">
                                    </div>
                                </div>
                            </template>
                            <div class="option">
                                <div class="option-name">卡拉OK效果</div>
                                <div class="option-operation">
                                    <div class="toggle" @click="toggleTaskbarLyricKaraoke()">
                                        <div class="toggle-off" :class="{ 'toggle-on-in': taskbarLyricKaraoke }">
                                            {{ taskbarLyricKaraoke ? '已开启' : '已关闭' }}</div>
                                        <Transition name="toggle">
                                            <div class="toggle-on" v-show="taskbarLyricKaraoke"></div>
                                        </Transition>
                                    </div>
                                </div>
                            </div>
                            <div class="option" v-if="taskbarLyricKaraoke">
                                <div class="option-name">卡拉OK颜色</div>
                                <div class="option-operation taskbar-color-operation">
                                    <input class="color-input" type="color" v-model="taskbarLyricKaraokeColor"
                                        @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option" v-if="taskbarLyricKaraoke">
                                <div class="option-name">晕染半径(px)</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricGlowRadius" name="taskbarLyricGlowRadius" type="number"
                                        min="0" max="24" step="1" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">水平偏移(px)</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricOffsetX" name="taskbarLyricOffsetX" type="number" min="-6000"
                                        max="6000" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">垂直偏移(px)</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricOffsetY" name="taskbarLyricOffsetY" type="number" min="-400"
                                        max="400" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option" v-if="taskbarLyricHasBackground">
                                <div class="option-name">背景透明度(%)</div>
                                <div class="option-operation">
                                    <input v-model.number="taskbarLyricBackgroundAlpha" name="taskbarLyricBackgroundAlpha"
                                        type="number" min="0" max="100" @change="persistTaskbarLyricStyle()">
                                </div>
                            </div>
                            <div class="option">
                                <div class="option-name">提示</div>
                                <div class="option-operation option-hint">
                                    文字颜色选「自动」时跟随 Windows 深浅色主题；显示位置相对整个任务栏（多屏时为主显示器）；偏移以像素为单位，正数向右/向下移动，实际可用范围取决于屏幕尺寸
                                </div>
                            </div>
                        </template>
                    </div>
                </div>
                <div class="settings-item">
                    <h2 class="item-title">本地</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option" v-if="playerStore.musicVideo">
                            <div class="option-name">音乐视频缓存</div>
                            <div class="select-download-folder">
                                <div class="selected-folder" :title="videoFolder || ''">{{ videoFolder ? videoFolder : '待选择' }}
                                </div>
                                <div class="select-option" @click="selectFolder('video')">选择</div>
                                <div class="select-option select-option-secondary" @click="manualInputFolder('video')">手动输入</div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">下载目录</div>
                            <div class="select-download-folder">
                                <div class="selected-folder" :title="downloadFolder || ''">{{ downloadFolder ? downloadFolder :
                                    '待选择' }}</div>
                                <div class="select-option" @click="selectFolder('download')">选择</div>
                                <div class="select-option select-option-secondary" @click="manualInputFolder('download')">手动输入</div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">本地目录</div>
                            <div class="local-folder">
                                <div class="selected-local-folder-item">
                                    <div class="selected-folder" :title="item" @contextmenu="deleteLocalFolder(index)"
                                        v-for="(item, index) in localFolder" :key="index">{{ item ? item : '请添加' }}</div>
                                    <div class="tip">可同时添加多个目录；右键移除不需要的目录。路径需为绝对路径（Linux/macOS 多为「/home/…」开头；Windows 为盘符路径）。数据量过大时扫描会较慢。</div>
                                    <div class="tip tip-linux" v-if="isLinuxLikePath">Linux：若系统文件选择器异常（如部分 Wayland 环境），请用「手动输入」填写目录路径。</div>
                                </div>
                                <div class="add-option" @click="selectFolder('local')">添加</div>
                                <div class="add-option add-option-secondary" @click="manualInputFolder('local')">手动输入路径</div>
                            </div>
                        </div>
                        <div class="option option-nas-sync" v-if="showNasSync">
                            <div class="option-name">账户同步到 NAS</div>
                            <div class="tip">
                                此项仅同步网易与 B 站登录态，多浏览器共用；关同步或退出登录会清 NAS 副本。
                            </div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleSyncProfileToNas">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': syncProfileToNas }">
                                        {{ syncProfileToNas ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="syncProfileToNas"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="settings-item">
                    <h2 class="item-title">下载</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option">
                            <div class="option-name">下载歌曲封面</div>
                            <div class="option-operation">
                                <div class="toggle" @click="downloadCover = !downloadCover; setAppSettings()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': downloadCover }">
                                        {{ downloadCover ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="downloadCover"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">下载歌曲信息</div>
                            <div class="option-operation">
                                <div class="toggle" @click="downloadInfo = !downloadInfo; setAppSettings()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': downloadInfo }">
                                        {{ downloadInfo ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="downloadInfo"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">下载歌词</div>
                            <div class="option-operation">
                                <div class="toggle" @click="downloadLyric = !downloadLyric; setAppSettings()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': downloadLyric }">
                                        {{ downloadLyric ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="downloadLyric"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="settings-item" v-if="!isWebClient">
                    <h2 class="item-title">快捷键</h2>
                    <div class="line"></div>
                    <div class="item-options" tabindex='0' @keydown="inputShortcut($event)">
                        <div class="option">
                            <div class="option-name">开启全局快捷键</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleGlobalShortcuts">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': globalShortcuts }">{{ globalShortcuts
                                        ?
                                        '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="globalShortcuts"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="shortcuts-title">
                            <div class="title-function">功能说明</div>
                            <div class="title-shortcuts">快捷键</div>
                            <div class="title-globalShortcuts" :class="{ 'forbid-shortcuts': !globalShortcuts }">全局快捷键</div>
                        </div>
                        <div class="shortcuts" v-for="(item, index) in shortcutsList" :key="index">
                            <div class="shortcut-name">{{ item.name }}</div>
                            <div class="shortcut"
                                :class="{ 'shortcut-selected': (selectedShortcut && selectedShortcut.id == item.id && !selectedShortcut.type) }"
                                @click.stop="changeShortcut(item.id, false)">{{ formatShortcutName(item.shortcut) }}</div>
                            <div class="globalShortcut"
                                :class="{ 'shortcut-selected': (selectedShortcut && selectedShortcut.id == item.id && selectedShortcut.type), 'forbid-shortcuts': !globalShortcuts }"
                                @click.stop="changeShortcut(item.id, true)">{{ formatShortcutName(item.globalShortcut) }}
                            </div>
                        </div>
                        <div class="default-shortcuts" @click="setDefaultShortcuts()">恢复默认快捷键</div>
                    </div>
                </div>
                <div class="settings-item">
                    <h2 class="item-title">其他</h2>
                    <div class="line"></div>
                    <div class="item-options">
                        <div class="option">
                            <div class="option-name">开启首页页面</div>
                            <div class="option-operation">
                                <div class="toggle" @click="userStore.homePage = !userStore.homePage">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': userStore.homePage }">
                                        {{ userStore.homePage ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="userStore.homePage"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启云盘页面</div>
                            <div class="option-operation">
                                <div class="toggle" @click="userStore.cloudDiskPage = !userStore.cloudDiskPage">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': userStore.cloudDiskPage }">
                                        {{ userStore.cloudDiskPage ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="userStore.cloudDiskPage"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启听歌识曲</div>
                            <div class="option-operation">
                                <div class="toggle" @click="userStore.audioMatchPage = !userStore.audioMatchPage">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': userStore.audioMatchPage }">
                                        {{ userStore.audioMatchPage ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="userStore.audioMatchPage"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启心动模式</div>
                            <div class="option-operation">
                                <div class="toggle" @click="userStore.heartbeatPage = !userStore.heartbeatPage">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': userStore.heartbeatPage }">
                                        {{ userStore.heartbeatPage ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="userStore.heartbeatPage"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">开启一起听页面</div>
                            <div class="option-operation">
                                <div class="toggle" @click="userStore.listenTogetherPage = !userStore.listenTogetherPage">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': userStore.listenTogetherPage }">
                                        {{ userStore.listenTogetherPage ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="userStore.listenTogetherPage"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">自定义字体</div>
                            <div class="custom-font local-folder">
                                <!-- <div class="custom-font-path">{{customFont ? customFont : '未设置'}}</div> -->
                                <input type="text" placeholder="输入本地已安装字体名字" @blur="setCustomFont()"
                                    v-model.lazy="customFont">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">退出应用时</div>
                            <div class="option-operation">
                                <Selector v-model="quitApp" :options="quitAppOptions" @update:modelValue="persistWebSettingsFromForm"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">更新源</div>
                            <div class="option-operation">
                                <Selector v-model="updateSource" :options="updateSourceOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">更新渠道</div>
                            <div class="option-operation">
                                <Selector v-model="updateChannel" :options="updateChannelOptions"
                                    @update:modelValue="setAppSettings()"></Selector>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">自动更新</div>
                            <div class="option-operation">
                                <div class="toggle" @click="autoUpdate = !autoUpdate; setAppSettings()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': autoUpdate }">
                                        {{ autoUpdate ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="autoUpdate"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">自动选择最快镜像站</div>
                            <div class="option-operation">
                                <div class="toggle" @click="autoMirror = !autoMirror; setAppSettings()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': autoMirror }">
                                        {{ autoMirror ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="autoMirror"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient && !autoMirror">
                            <div class="option-name">自定义 GitHub 镜像站</div>
                            <div class="option-operation">
                                <input type="text" v-model="githubMirror" placeholder="留空使用官方源，如 https://gh.llkk.cc/" @change="persistWebSettingsFromForm()">
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">测试镜像站速度</div>
                            <div class="option-operation">
                                <div class="button" @click="testMirrors()" :class="{ 'testing': isTestingMirror }">
                                    {{ isTestingMirror ? '测试中...' : '开始测试' }}
                                </div>
                            </div>
                        </div>
                        <div class="mirror-results" v-if="mirrorResults.length > 0">
                            <div class="mirror-result-item" v-for="(result, index) in mirrorResults" :key="result.name">
                                <span class="mirror-rank">{{ index + 1 }}.</span>
                                <span class="mirror-name">{{ result.name }}</span>
                                <span class="mirror-latency">{{ result.latency }}ms</span>
                            </div>
                        </div>
                        <div class="option" v-if="!isWebClient">
                            <div class="option-name">更新加速地址</div>
                            <div class="option-operation">
                                <input type="text" v-model="updateProxy" placeholder="留空不加速，如 https://gh.llkk.cc/" @change="persistWebSettingsFromForm()">
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">日志落盘</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleLogToFile">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': logToFile }">
                                        {{ logToFile ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="logToFile"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                        <div class="option" v-if="logToFile">
                            <div class="option-name">日志目录</div>
                            <div class="option-operation">
                                <div class="log-dir">
                                    <div class="log-dir-path" :title="logDir">{{ logDir || '获取中...' }}</div>
                                    <div class="button" v-if="!isWebClient" @click="openLogDir()">打开文件夹</div>
                                </div>
                            </div>
                        </div>
                        <div class="option">
                            <div class="option-name">解锁灰色歌曲</div>
                            <div class="option-operation">
                                <div class="toggle" @click="toggleUnblock()">
                                    <div class="toggle-off" :class="{ 'toggle-on-in': unblockEnabled }">
                                        {{ unblockEnabled ? '已开启' : '已关闭' }}</div>
                                    <Transition name="toggle">
                                        <div class="toggle-on" v-show="unblockEnabled"></div>
                                    </Transition>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
            <div class="app-version">
                <div class="app-icon">
                    <img src="../assets/icon/icon.ico" alt="">
                </div>
                <div class="version">V{{ appVersion }}</div>
                <div v-if="!isWebClient" class="check-update-btn" @click="checkForUpdate()" :class="{ 'checking': isCheckingUpdate }">
                    {{ isCheckingUpdate ? '检查中...' : '检查更新' }}
                </div>
                <div class="app-author" @click="toGithub()">Made by Kaidesuyo</div>
                <div class="app-author" @click="toJinghuaGithub()">Modified by jinghuashang</div>
            </div>
        </div>
    </div>
</template>

<style scoped lang="scss">
.settings-page {
    width: 100%;
    height: 100%;

    .view-control {
        margin-bottom: 15Px;
        margin-left: -8Px;
        height: 32Px;
        display: flex;
        flex-direction: row;
        align-items: center;

        svg {
            padding: 8Px;
            width: 32Px;
            height: 32Px;
            float: left;
            transition: 0.2s;

            &:hover {
                cursor: pointer;
                opacity: 0.7;
            }

            &:active {
                transform: scale(0.9);
            }
        }

        .router-last {
            margin-right: 5Px;
        }

        .setting-title {
            font: 17Px SourceHanSansCN-Bold;
            color: black;

            .save {
                font-size: 15px;
                padding: 6px;
                background-color: rgba(255, 255, 255, 0.35);
                transition: 0.1s;

                &:hover {
                    cursor: pointer;
                    opacity: 0.8;
                }

                &:active {
                    opacity: 0.5;
                }
            }
        }
    }

    .settings-container {
        margin: 0 auto;
        padding-bottom: 140px;
        width: 80%;
        height: calc(100% - 47px);
        overflow: auto;

        &::-webkit-scrollbar {
            display: none;
        }

        .settings-title {
            font-family: SourceHanSansCN-Bold;
            color: black;
            text-align: left;
        }

        .settings-user-info {
            padding: 10px 40px;
            width: 100%;
            min-height: 100px;
            background-color: rgba(255, 255, 255, 0.35);
            display: flex;
            flex-direction: row;
            align-items: center;
            justify-content: space-between;

            .user {
                display: flex;
                flex-direction: row;
                align-items: center;

                .user-head {
                    margin-right: 15px;
                    width: 70px;
                    height: 70px;
                    border-radius: 50%;
                    overflow: hidden;

                    img {
                        width: 100%;
                        height: 100%;
                    }
                }

                .user-info {
                    .user-name {
                        font: 20px Source Han Sans;
                        font-weight: bold;
                        color: black;
                    }

                    .user-level {
                        margin-top: 4px;
                        display: flex;
                        flex-direction: row;
                        align-items: center;
                        gap: 8px;

                        .level-badge {
                            font: 12px SourceHanSansCN-Bold;
                            color: #1a1a1a;
                            background: #d4d4d4;
                            padding: 2px 10px;
                            clip-path: polygon(8px 0, 100% 0, calc(100% - 6px) 100%, 0 100%);
                            white-space: nowrap;
                        }

                        .level-progress {
                            width: 80px;
                            height: 5px;
                            background-color: rgba(0, 0, 0, 0.08);
                            overflow: hidden;

                            .level-progress-bar {
                                height: 100%;
                                background: #1a1a1a;
                                transition: width 0.5s;
                            }
                        }
                    }

                    .user-vip {
                        margin-top: 6px;
                        display: flex;
                        flex-direction: row;
                        align-items: center;
                        gap: 6px;

                        img {
                            height: 18Px;
                            flex-shrink: 0;
                        }

                        .vip-text {
                            display: flex;
                            flex-direction: row;
                            align-items: baseline;
                            gap: 8px;
                        }

                        .vip-label {
                            font: 11px SourceHanSansCN-Bold;
                            color: #1a1a1a;
                            white-space: nowrap;
                            border: 1px solid #1a1a1a;
                            padding: 1px 6px;
                        }

                        .vip-expire {
                            font: 11px SourceHanSansCN-Bold;
                            color: #888;
                            white-space: nowrap;
                        }
                    }
                }
            }

            .logout {
                font: 14Px SourceHanSansCN-Bold;
                font-weight: bold;
                color: black;
                transition: 0.2s;

                &:hover {
                    cursor: pointer;
                }

                &:active {
                    transform: scale(0.95);
                }
            }
        }

        .settings {
            width: 100%;

            .settings-item {
                margin-top: 45px;
                width: 100%;

                .item-title {
                    margin: 0;
                    font: 20Px SourceHanSansCN-Bold;
                    color: black;
                    font-family: SourceHanSansCN-Bold;
                    color: black;
                    text-align: left;
                }

                .line {
                    margin-top: 8px;
                    margin-bottom: 25px;
                    width: 100%;
                    height: 0.5px;
                    background-color: rgba(0, 0, 0, 0.2);
                }

                .item-options {
                    outline: none;

                    .option {
                        margin-bottom: 32px;
                        display: flex;
                        flex-direction: row;
                        align-items: center;
                        justify-content: space-between;

                        &.option-nas-sync {
                            align-items: flex-start;
                            gap: 12px;

                            .option-name {
                                flex: 0 0 auto;
                                max-width: 200px;
                            }

                            .tip {
                                flex: 1 1 auto;
                                min-width: 0;
                                margin-top: 2px;
                                font: 10px SourceHanSansCN-Bold;
                                color: black;
                                text-align: right;
                            }

                            .option-operation {
                                flex: 0 0 auto;
                                margin-top: 0;
                            }
                        }

                        .option-name {
                            font-family: SourceHanSansCN-Bold;
                            font-size: 16px;
                            color: black;
                            text-align: left;
                        }

                        input,
                        .selector {
                            margin-right: 1px;
                            width: 200px;
                            height: 34px;
                            padding: 5px 1px;
                            background-color: rgba(255, 255, 255, 0.35);
                            color: black;
                            border: none;
                            outline: none;
                            appearance: none;
                            font: 13px SourceHanSansCN-Bold;
                            text-align: center;
                            transition: 0.2s;

                            &:hover {
                                cursor: pointer;
                                opacity: 0.8;
                                box-shadow: 0 0 0 1px black;
                            }
                        }

                        select {
                            padding: 8px 10px;
                        }

                        option {
                            background-color: rgba(255, 255, 255, 0.35);
                            border: none;
                            outline: none;
                        }

                        /* 任务栏区块：颜色选择器与左右并排的开关 */
                        .taskbar-color-operation {
                            display: flex;
                            flex-direction: row;
                            align-items: center;
                            justify-content: flex-end;

                            .toggle {
                                width: 200px;
                            }
                        }

                        .color-input {
                            width: 60px;
                            height: 34px;
                            padding: 2px 4px;
                            margin-left: 8px;
                            background-color: rgba(255, 255, 255, 0.35);
                            border: none;
                            outline: none;
                            cursor: pointer;
                        }

                        .option-hint {
                            max-width: 460px;
                            font: 11px SourceHanSansCN-Bold;
                            color: rgba(0, 0, 0, 0.55);
                            line-height: 1.5;
                            text-align: right;
                        }

                        .toggle {
                            margin-right: 1px;
                            height: 34px;
                            width: 200px;
                            position: relative;
                            overflow: hidden;

                            &:hover {
                                cursor: pointer;
                            }

                            .toggle-on,
                            .toggle-off {
                                padding: 5px 10px;
                                width: 100%;
                                height: 100%;
                                font: 13px SourceHanSansCN-Bold;
                                transition: 0.2s;
                                line-height: 24px;
                            }

                            .toggle-off {
                                background-color: rgba(255, 255, 255, 0.35);
                            }

                            .toggle-on {
                                background-color: black;
                                position: absolute;
                                top: 0;
                                left: 0;
                                z-index: -1;
                            }

                            .toggle-on-in {
                                color: white;
                                background-color: transparent;
                            }
                        }

                        .button {
                            margin-right: 1px;
                            padding: 5px 10px;
                            width: 200px;
                            background-color: rgba(255, 255, 255, 0.35);
                            font: 13px SourceHanSansCN-Bold;

                            &:hover {
                                cursor: pointer;
                                opacity: 0.8;
                                box-shadow: 0 0 0 1px black;
                            }
                        }

                        .log-dir {
                            display: flex;
                            flex-direction: row;
                            align-items: center;

                            .log-dir-path {
                                max-width: 320px;
                                overflow: hidden;
                                text-overflow: ellipsis;
                                white-space: nowrap;
                                font: 13px SourceHanSansCN-Bold;
                                color: #888;
                            }

                            .button {
                                margin-left: 10px;
                                width: auto;
                                min-width: 100px;
                                text-align: center;
                            }
                        }

                        .select-download-folder {
                            display: flex;
                            flex-direction: row;
                            align-items: center;

                            .selected-folder {
                                width: 50vw;
                                height: 30px;
                                background-color: rgba(255, 255, 255, 0.35);
                                font: 13px SourceHanSansCN-Bold;
                                color: black;
                                line-height: 30px;
                                overflow: hidden;
                            }

                            .select-option {
                                margin-right: 2px;
                                margin-left: 15px;
                                padding: 5px 15px;
                                font: 13px SourceHanSansCN-Bold;
                                color: black;
                                background-color: rgba(255, 255, 255, 0.35);
                                transition: 0.2s;
                                white-space: nowrap;

                                &:hover {
                                    cursor: pointer;
                                    opacity: 0.8;
                                    box-shadow: 0 0 0 1px black;
                                }
                            }

                            .select-option-secondary {
                                margin-left: 8px;
                            }
                        }

                        .local-folder {
                            display: flex;
                            flex-direction: row;
                            align-items: center;

                            .selected-local-folder-item {
                                display: flex;
                                flex-direction: column;

                                .selected-folder {
                                    margin-bottom: 10px;
                                    width: 50vw;
                                    height: 30px;
                                    background-color: rgba(255, 255, 255, 0.35);
                                    font: 13px SourceHanSansCN-Bold;
                                    color: black;
                                    line-height: 30px;
                                    overflow: hidden;
                                }

                                .tip {
                                    font: 10px SourceHanSansCN-Bold;
                                    color: black;
                                    text-align: right;
                                }

                                .tip-linux {
                                    margin-top: 4px;
                                    opacity: 0.85;
                                    text-align: right;
                                }
                            }

                            .add-option {
                                margin-right: 2px;
                                margin-left: 15px;
                                padding: 5px 15px;
                                font: 13px SourceHanSansCN-Bold;
                                color: black;
                                background-color: rgba(255, 255, 255, 0.35);
                                transition: 0.2s;
                                white-space: nowrap;

                                &.selected {
                                    color: white;
                                    background-color: black;
                                    box-shadow: 0 0 0 1px black;
                                }

                                &:hover {
                                    cursor: pointer;
                                    opacity: 0.8;
                                    box-shadow: 0 0 0 1px black;
                                }
                            }

                            .add-option-secondary {
                                margin-left: 8px;
                            }
                        }

                        .custom-font {
                            .custom-font-path {
                                width: 50vw;
                                height: 30px;
                                background-color: rgba(255, 255, 255, 0.35);
                                font: 13px SourceHanSansCN-Bold;
                                color: black;
                                line-height: 30px;
                                overflow: hidden;
                            }
                        }
                    }

                    .mirror-results {
                        margin-top: 15px;
                        padding: 10px;
                        background-color: rgba(255, 255, 255, 0.35);
                        font: 13px SourceHanSansCN-Bold;
                        color: black;

                        .mirror-result-item {
                            display: flex;
                            flex-direction: row;
                            align-items: center;
                            margin-bottom: 8px;

                            &:last-child {
                                margin-bottom: 0;
                            }

                            .mirror-rank {
                                width: 25px;
                                font-weight: bold;
                            }

                            .mirror-name {
                                flex: 1;
                            }

                            .mirror-latency {
                                width: 80px;
                                text-align: right;
                                color: #666;
                            }
                        }
                    }

                    .button {
                        &.testing {
                            opacity: 0.6;
                            cursor: not-allowed;
                        }
                    }
                    

                    .forbid-shortcuts {
                        opacity: 0.5;
                        pointer-events: none;
                    }

                    .shortcuts-title {
                        font: 14px SourceHanSansCN-Bold;
                        color: black;
                        display: flex;
                        flex-direction: row;
                        align-items: center;
                        text-align: left;

                        div {
                            margin-right: 15px;
                            padding: 0 6px;
                        }

                        .title-function {
                            min-width: 130px;
                        }

                        .title-shortcuts,
                        .title-globalShortcuts {
                            min-width: 200px;
                        }
                    }

                    .shortcuts {
                        font: 14px SourceHanSansCN-Bold;
                        color: black;
                        display: flex;
                        flex-direction: row;
                        display: flex;
                        flex-direction: row;
                        align-items: center;
                        text-align: left;

                        div {
                            margin-top: 15px;
                            margin-right: 15px;
                            padding: 6px;
                            background-color: rgba(255, 255, 255, 0.35);
                        }

                        .shortcut-name {
                            min-width: 130px;
                            background-color: transparent;
                        }

                        .shortcut,
                        .globalShortcut {
                            min-width: 200px;

                            &:hover {
                                cursor: pointer;
                            }
                        }

                        .shortcut-selected {
                            box-shadow: 0 0 0 1px black;
                        }
                    }

                    .default-shortcuts {
                        margin-top: 15px;
                        margin-left: 1px;
                        width: 120px;
                        padding: 6px;
                        background-color: rgba(255, 255, 255, 0.35);
                        font: 14px SourceHanSansCN-Bold;
                        transition: 0.2s;
                        color: black;

                        &:hover {
                            cursor: pointer;
                            box-shadow: 0 0 0 1px black;
                        }
                    }
                }
            }
        }

        .app-version {
            display: flex;
            flex-direction: column;
            align-items: center;

            .app-icon {
                margin-bottom: 10px;
                width: 65px;
                height: 65px;

                img {
                    width: 100%;
                    height: 100%;
                }
            }

            .version {
                font: 14px Geometos;
                color: black;
            }

            .check-update-btn {
                margin-top: 15px;
                padding: 8px 20px;
                background-color: rgba(255, 255, 255, 0.35);
                font: 14px SourceHanSansCN-Bold;
                color: black;
                transition: 0.2s;
                cursor: pointer;

                &:hover {
                    opacity: 0.8;
                    box-shadow: 0 0 0 1px black;
                }

                &:active {
                    transform: scale(0.95);
                }

                &.checking {
                    opacity: 0.6;
                    cursor: not-allowed;
                }
            }

            .app-author {
                margin-top: 10px;
                font: 14px Bender-Bold;
                color: black;

                &:hover {
                    cursor: pointer;
                    text-decoration: underline;
                }
            }
        }
    }
}

.toggle-enter-active,
.toggle-leave-active {
    transition: 0.1s;
}

.toggle-enter-from,
.toggle-leave-to {
    transform: translateX(-100%)
}
</style>