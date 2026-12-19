<script setup>
  import { computed, ref, watch, onMounted, onBeforeUnmount } from 'vue'
  import { useRouter } from 'vue-router'
  import { getSongsDetail } from '../api/song'
  import { getAlbumDetail } from '../api/album'
  import { getPlaylistDetail } from '../api/playlist'
  import { getArtistDetail } from '../api/artist'
  import { getMVDetail } from '../api/mv'
  import { playAll, songTime2 } from '../utils/player'

  const props = defineProps({
    open: { type: Boolean, default: false },
    banner: { type: Object, default: null },
  })
  const emit = defineEmits(['close'])

  const router = useRouter()
  const info = ref(null)
  const loading = ref(false)
  const error = ref('')
  const themeRgb = ref('27, 49, 58')
  const DEFAULT_THEME_RGB = '27, 49, 58'
  const DEFAULT_THEME_BG_RGB = '231, 236, 241'
  // 由主色混入大量白色得到浅色主题底，避免弹窗使用暗色背景
  const themeBgRgb = computed(() => {
    const nums = String(themeRgb.value || '').split(',').map(v => Number(v.trim()))
    if (nums.length !== 3 || nums.some(n => !Number.isFinite(n))) return DEFAULT_THEME_BG_RGB
    return nums.map(v => Math.round(v * 0.26 + 255 * 0.74)).join(', ')
  })
  let requestSeq = 0
  let themeSeq = 0

  const imageUrl = (url, width, height) => {
    if (!url) return ''
    if (/^https?:\/\//i.test(url) && !url.includes('?')) return `${url}?param=${width}y${height}`
    return url
  }

  const formatDate = (ms) => {
    if (!ms) return ''
    const date = new Date(Number(ms))
    if (Number.isNaN(date.getTime())) return ''
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
  }

  const joinNames = (list) => (Array.isArray(list) ? list : [])
    .map(item => item && item.name)
    .filter(Boolean)
    .join(' / ')

  const songArtist = (song) => joinNames(song && (song.ar || song.artists)) || '未知歌手'

  const TYPE_MAP = {
    1: 'song',
    10: 'album',
    1000: 'playlist',
    1004: 'mv',
    1006: 'artist',
    1014: 'mv',
  }

  const loadThemeImage = (url) => new Promise((resolve, reject) => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    let settled = false
    const finish = (ok) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      if (ok) resolve(img)
      else reject(new Error('theme image load failed'))
    }
    const timer = setTimeout(() => finish(false), 3500)
    img.onload = () => finish(true)
    img.onerror = () => finish(false)
    img.src = url
  })

  const normalizeThemeRgb = (r, g, b) => {
    // 控制明度与饱和度，避免主题色过暗、过白或发灰
    const lum = (r + g + b) / 3
    const targetLum = Math.min(142, Math.max(82, lum))
    const scale = lum > 0 ? targetLum / lum : 1
    r *= scale
    g *= scale
    b *= scale
    const gray = (r + g + b) / 3
    const sat = 1.22
    r = gray + (r - gray) * sat
    g = gray + (g - gray) * sat
    b = gray + (b - gray) * sat
    return [r, g, b].map((v) => Math.round(Math.max(0, Math.min(255, v)))).join(', ')
  }

  const extractThemeColor = async (url) => {
    const img = await loadThemeImage(url)
    const size = 24
    const canvas = document.createElement('canvas')
    canvas.width = size
    canvas.height = size
    const ctx = canvas.getContext('2d', { willReadFrequently: true })
    if (!ctx) return ''
    ctx.drawImage(img, 0, 0, size, size)
    const { data } = ctx.getImageData(0, 0, size, size)
    const buckets = new Map()
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] < 128) continue
      const r = data[i]
      const g = data[i + 1]
      const b = data[i + 2]
      const max = Math.max(r, g, b)
      const min = Math.min(r, g, b)
      const sat = (max - min) / 255
      const lum = (r + g + b) / 765
      const lightPenalty = lum > 0.8 ? Math.max(0.05, 1 - (lum - 0.8) * 2.5) : 1
      const weight = Math.max(0.02, (0.08 + sat * 1.45 + Math.max(0, lum - 0.25) * 0.22) * lightPenalty)
      const key = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4)
      const bucket = buckets.get(key) || { r: 0, g: 0, b: 0, w: 0 }
      bucket.r += r * weight
      bucket.g += g * weight
      bucket.b += b * weight
      bucket.w += weight
      buckets.set(key, bucket)
    }
    let best = null
    for (const bucket of buckets.values()) {
      if (!best || bucket.w > best.w) best = bucket
    }
    if (!best || !best.w) return ''
    return normalizeThemeRgb(best.r / best.w, best.g / best.w, best.b / best.w)
  }

  const resolveTheme = async (banner) => {
    const seq = ++themeSeq
    themeRgb.value = DEFAULT_THEME_RGB
    const raw = banner && (banner.pic || banner.imageUrl)
    if (!raw) return
    try {
      const rgb = await extractThemeColor(imageUrl(raw, 240, 140))
      if (seq === themeSeq && rgb) themeRgb.value = rgb
    } catch (_) {}
  }

  const resolveTarget = (banner) => {
    if (!banner) return { type: 'external', id: '', url: '' }
    const rawType = banner.targetType != null ? String(banner.targetType) : ''
    let type = TYPE_MAP[rawType] || ''
    let id = banner.targetId ? String(banner.targetId) : ''
    const url = String(banner.url || '')
    const orpheusMatch = url.match(/^orpheus:\/\/(song|album|playlist|artist|mv)\/(\d+)/i)
    if (orpheusMatch) {
      if (!type) type = orpheusMatch[1].toLowerCase()
      if (!id) id = orpheusMatch[2]
    }
    if (!type && /^https?:\/\//i.test(url)) return { type: 'external', id: '', url }
    return { type: type || 'external', id, url }
  }

  const buildSongInfo = (song) => {
    const album = song.al || song.album || {}
    const meta = []
    if (album.name) meta.push({ label: '专辑', value: album.name })
    const durationSec = Math.round((Number(song.dt) || 0) / 1000)
    if (durationSec) meta.push({ label: '时长', value: songTime2(durationSec) })
    const publishDate = formatDate(song.publishTime || album.publishTime)
    if (publishDate) meta.push({ label: '发行', value: publishDate })
    const actions = [{ type: 'play', text: '播放歌曲', primary: true, songs: [song] }]
    if (album.id) actions.push({ type: 'route', text: '查看专辑', path: '/mymusic/album/' + album.id })
    return {
      label: '歌曲',
      title: song.name || '未知歌曲',
      subtitle: songArtist(song),
      cover: imageUrl(album.picUrl || song.picUrl, 320, 320),
      meta,
      desc: '',
      tracks: [],
      actions,
    }
  }

  const buildAlbumInfo = (album, songs) => {
    const visibleSongs = (Array.isArray(songs) ? songs : []).filter(Boolean)
    const meta = []
    const publishDate = formatDate(album.publishTime)
    if (publishDate) meta.push({ label: '发行', value: publishDate })
    if (album.company) meta.push({ label: '公司', value: album.company })
    const count = Number(album.size) || visibleSongs.length
    if (count) meta.push({ label: '曲目', value: count + ' 首' })
    const actions = []
    if (visibleSongs.length) actions.push({ type: 'play', text: '播放专辑', primary: true, songs: visibleSongs })
    if (album.id) actions.push({ type: 'route', text: '查看专辑', path: '/mymusic/album/' + album.id, primary: !visibleSongs.length })
    return {
      label: '专辑',
      title: album.name || '未知专辑',
      subtitle: joinNames(album.artists) || (album.artist && album.artist.name) || '未知歌手',
      cover: imageUrl(album.picUrl || album.blurPicUrl, 320, 320),
      meta,
      desc: album.description || '',
      tracks: visibleSongs.slice(0, 6).map(song => ({ name: song.name || '未知歌曲', artist: songArtist(song) })),
      actions,
    }
  }

  const buildPlaylistInfo = (playlist) => {
    const tracks = (Array.isArray(playlist.tracks) ? playlist.tracks : []).filter(Boolean)
    const meta = []
    if (playlist.creator && playlist.creator.nickname) meta.push({ label: '创建者', value: playlist.creator.nickname })
    const count = Number(playlist.trackCount) || tracks.length
    if (count) meta.push({ label: '歌曲', value: count + ' 首' })
    const actions = []
    if (tracks.length) actions.push({ type: 'play', text: '播放歌单', primary: true, songs: tracks })
    if (playlist.id) actions.push({ type: 'route', text: '查看歌单', path: '/mymusic/playlist/' + playlist.id, primary: !tracks.length })
    return {
      label: '歌单',
      title: playlist.name || '推荐歌单',
      subtitle: playlist.creator && playlist.creator.nickname ? '由 ' + playlist.creator.nickname + ' 创建' : '精选歌单',
      cover: imageUrl(playlist.coverImgUrl, 320, 320),
      meta,
      desc: playlist.description || '',
      tracks: tracks.slice(0, 6).map(song => ({ name: song.name || '未知歌曲', artist: songArtist(song) })),
      actions,
    }
  }

  const buildArtistInfo = (artist) => {
    const alias = Array.isArray(artist.alias) ? artist.alias.join(' / ') : ''
    const meta = []
    if (artist.musicSize) meta.push({ label: '单曲', value: artist.musicSize + ' 首' })
    if (artist.albumSize) meta.push({ label: '专辑', value: artist.albumSize + ' 张' })
    return {
      label: '歌手',
      title: artist.name || '未知歌手',
      subtitle: alias || '歌手',
      cover: imageUrl(artist.picUrl || artist.img1v1Url, 320, 320),
      meta,
      desc: artist.briefDesc || '',
      tracks: [],
      actions: artist.id ? [{ type: 'route', text: '查看歌手', path: '/mymusic/artist/' + artist.id, primary: true }] : [],
    }
  }

  const buildMvInfo = (detail, id) => {
    const meta = []
    const publishDate = formatDate(detail.publishTime)
    if (publishDate) meta.push({ label: '发行', value: publishDate })
    if (detail.duration) meta.push({ label: '时长', value: songTime2(Math.round(detail.duration / 1000)) })
    return {
      label: 'MV',
      title: detail.name || '官方 MV',
      subtitle: detail.artistName || '未知歌手',
      cover: imageUrl(detail.cover || detail.picUrl, 320, 320),
      meta,
      desc: detail.desc || '',
      tracks: [],
      actions: id ? [{ type: 'route', text: '播放 MV', path: '/mv/' + id, primary: true }] : [],
    }
  }

  const buildExternalInfo = (banner, target) => {
    const url = String((target && target.url) || '')
    const isHttp = /^https?:\/\//i.test(url)
    return {
      label: (banner && banner.typeTitle) || '推荐',
      title: (banner && banner.typeTitle) || '首页推荐',
      subtitle: isHttp ? '打开链接查看完整内容' : '',
      cover: imageUrl(banner && (banner.pic || banner.imageUrl), 320, 320),
      meta: [],
      desc: '',
      tracks: [],
      actions: isHttp ? [{ type: 'link', text: '打开链接', primary: true, url }] : [],
    }
  }

  const loadDetail = async (banner) => {
    const seq = ++requestSeq
    info.value = null
    loading.value = true
    error.value = ''
    const target = resolveTarget(banner)
    try {
      let next = null
      if (target.type === 'song' && target.id) {
        const res = await getSongsDetail([target.id])
        const song = res && res.songs && res.songs[0]
        if (!song) throw new Error('song not found')
        next = buildSongInfo(song)
      } else if (target.type === 'album' && target.id) {
        const res = await getAlbumDetail({ id: target.id })
        if (!res || !res.album) throw new Error('album not found')
        next = buildAlbumInfo(res.album, res.songs)
      } else if (target.type === 'playlist' && target.id) {
        const res = await getPlaylistDetail({ id: target.id })
        const playlist = res && (res.playlist || res)
        if (!playlist || !playlist.id) throw new Error('playlist not found')
        next = buildPlaylistInfo(playlist)
      } else if (target.type === 'artist' && target.id) {
        const res = await getArtistDetail({ id: target.id })
        const artist = res && res.artist
        if (!artist) throw new Error('artist not found')
        next = buildArtistInfo(artist)
      } else if (target.type === 'mv' && target.id) {
        const res = await getMVDetail(target.id)
        const detail = res && (res.data || res)
        if (!detail || !detail.name) throw new Error('mv not found')
        next = buildMvInfo(detail, target.id)
      }
      if (seq !== requestSeq) return
      info.value = next || buildExternalInfo(banner, target)
    } catch (_) {
      if (seq !== requestSeq) return
      error.value = '暂时无法获取该推荐的详细信息'
      info.value = buildExternalInfo(banner, target)
    } finally {
      if (seq === requestSeq) loading.value = false
    }
  }

  watch(
    [() => props.open, () => props.banner],
    ([open, banner]) => {
      if (open && banner) {
        resolveTheme(banner)
        loadDetail(banner)
      } else {
        requestSeq++
        themeSeq++
        themeRgb.value = DEFAULT_THEME_RGB
        loading.value = false
        error.value = ''
      }
    },
    { immediate: true },
  )

  const bannerImage = computed(() => imageUrl(
    props.banner && (props.banner.pic || props.banner.imageUrl),
    720,
    280,
  ))
  const themeImage = computed(() => bannerImage.value || (info.value && info.value.cover) || '')
  const themeBackdropStyle = computed(() => (
    themeImage.value ? { backgroundImage: `url("${themeImage.value}")` } : null
  ))
  const bannerType = computed(() => (props.banner && props.banner.typeTitle) || '')
  const hasMeta = computed(() => !!(info.value && info.value.meta && info.value.meta.length))
  const hasTracks = computed(() => !!(info.value && info.value.tracks && info.value.tracks.length))
  const hasActions = computed(() => !!(info.value && info.value.actions && info.value.actions.length))

  const close = () => emit('close')

  const runAction = (action) => {
    if (!action) return
    if (action.type === 'play') {
      if (action.songs && action.songs.length) {
        playAll('banner', action.songs)
        close()
      }
      return
    }
    if (action.type === 'route') {
      close()
      router.push(action.path)
      return
    }
    if (action.type === 'link') {
      if (windowApi && typeof windowApi.toRegister === 'function') windowApi.toRegister(action.url)
      close()
    }
  }

  const onKeydown = (event) => {
    if (props.open && event.key === 'Escape') close()
  }
  onMounted(() => window.addEventListener('keydown', onKeydown))
  onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>

<template>
  <Teleport to="body">
    <Transition name="banner-detail">
      <div v-if="open" class="banner-detail-mask" @click.self="close" :style="{ '--bd-theme-rgb': themeRgb, '--bd-theme-bg-rgb': themeBgRgb }">
        <div class="banner-detail-card" role="dialog" aria-modal="true" :aria-label="(info && info.title) || bannerType || '推荐详情'">
          <div class="bd-backdrop" aria-hidden="true">
            <div class="bd-backdrop-image" :style="themeBackdropStyle"></div>
            <div class="bd-backdrop-tint"></div>
          </div>
          <span class="bd-mark bd-mark-tl"></span>
          <span class="bd-mark bd-mark-tr"></span>
          <span class="bd-mark bd-mark-bl"></span>
          <span class="bd-mark bd-mark-br"></span>

          <div class="bd-head">
            <div class="bd-kicker">
              <span class="bd-kicker-tag">BREAKING NEWS</span>
              <span class="bd-kicker-type">{{ bannerType || (info && info.label) || '推荐' }}</span>
            </div>
            <button type="button" class="bd-close" @click="close">关闭</button>
          </div>

          <div class="bd-scroll">
            <div v-if="bannerImage" class="bd-hero">
              <img :src="bannerImage" alt="">
            </div>

            <div class="bd-body">
              <div v-if="info && info.cover" class="bd-cover">
                <img :src="info.cover" alt="">
              </div>
              <div class="bd-main">
                <div class="bd-label" v-if="info && info.label">{{ info.label }}</div>
                <div class="bd-title">{{ (info && info.title) || bannerType || '推荐内容' }}</div>
                <div class="bd-sub" v-if="info && info.subtitle">{{ info.subtitle }}</div>
                <div class="bd-meta" v-if="hasMeta">
                  <span class="bd-meta-item" v-for="item in info.meta" :key="item.label">
                    <b>{{ item.label }}</b>{{ item.value }}
                  </span>
                </div>
                <div class="bd-status" v-if="loading">正在获取详情…</div>
                <div class="bd-status" v-else-if="error">{{ error }}</div>
                <p class="bd-desc" v-if="info && info.desc">{{ info.desc }}</p>
              </div>
            </div>

            <div class="bd-tracks" v-if="hasTracks">
              <div class="bd-tracks-title">
                <span>曲目</span>
                <small>TRACK LIST</small>
              </div>
              <div class="bd-tracks-grid">
                <div class="bd-track" v-for="(track, index) in info.tracks" :key="index">
                  <span class="bd-track-index">{{ String(index + 1).padStart(2, '0') }}</span>
                  <span class="bd-track-name">{{ track.name }}</span>
                  <span class="bd-track-artist">{{ track.artist }}</span>
                </div>
              </div>
            </div>
          </div>

          <div class="bd-foot" v-if="hasActions && !loading">
            <div class="bd-actions">
              <button
                type="button"
                class="bd-btn"
                :class="{ 'bd-btn--primary': action.primary }"
                v-for="action in info.actions"
                :key="action.type + action.text"
                @click="runAction(action)"
              >
                {{ action.text }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped lang="scss">
  .banner-detail-mask{
    position: fixed;
    inset: 0;
    z-index: 1200;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 28Px;
    box-sizing: border-box;
    background: rgba(12, 22, 26, 0.24);
    backdrop-filter: blur(6px);
  }
  .banner-detail-card{
    position: relative;
    isolation: isolate;
    display: flex;
    flex-direction: column;
    width: min(760Px, calc(100vw - 48Px));
    max-height: min(88vh, 840Px);
    overflow: hidden;
    box-sizing: border-box;
    background: #f3f7f9;
    border: 1Px solid rgba(0, 0, 0, 0.14);
    box-shadow: 0 24Px 70Px rgba(0, 0, 0, 0.18);
    color: #14191c;
    font-family: SourceHanSansCN-Bold, Arial, sans-serif;
  }
  .bd-backdrop{
    position: absolute;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    pointer-events: none;
    background: linear-gradient(145deg, rgb(var(--bd-theme-bg-rgb, 231, 236, 241)) 0%, #f8fafb 52%, rgb(var(--bd-theme-bg-rgb, 231, 236, 241)) 100%);
  }
  .bd-backdrop-image{
    position: absolute;
    inset: -36Px;
    background-position: center;
    background-size: cover;
    background-repeat: no-repeat;
    filter: blur(42Px) saturate(1.35) brightness(1.42);
    transform: scale(1.12);
    opacity: 0.34;
    mix-blend-mode: soft-light;
  }
  .bd-backdrop-tint{
    position: absolute;
    inset: 0;
    background:
      radial-gradient(100% 80% at 15% 0%, rgba(255, 255, 255, 0.82), transparent 64%),
      linear-gradient(180deg, rgba(255, 255, 255, 0.18) 0%, rgba(255, 255, 255, 0.38) 55%, rgba(255, 255, 255, 0.58) 100%);
  }
  .bd-mark{
    position: absolute;
    width: 6Px;
    height: 6Px;
    background: rgba(20, 25, 28, 0.48);
    z-index: 6;
  }
  .bd-mark-tl{ top: 6Px; left: 6Px; }
  .bd-mark-tr{ top: 6Px; right: 6Px; }
  .bd-mark-bl{ bottom: 6Px; left: 6Px; }
  .bd-mark-br{ bottom: 6Px; right: 6Px; }

  .bd-head{
    flex: 0 0 auto;
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14Px;
    padding: 18Px 22Px 14Px;
    background: rgba(255, 255, 255, 0.44);
    border-bottom: 1Px solid rgba(0, 0, 0, 0.1);
  }
  .bd-kicker{
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10Px;
  }
  .bd-kicker-tag{
    flex: 0 0 auto;
    padding: 3Px 8Px;
    background: #14191c;
    color: #fff;
    font: 10Px Geometos, Arial, sans-serif;
    letter-spacing: 0.06em;
    white-space: nowrap;
  }
  .bd-kicker-type{
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11Px;
    letter-spacing: 0.14em;
    color: rgba(20, 25, 28, 0.56);
  }
  .bd-close{
    flex: 0 0 auto;
    padding: 5Px 14Px;
    background: transparent;
    border: 1Px solid rgba(20, 25, 28, 0.58);
    border-radius: 0;
    color: rgba(20, 25, 28, 0.86);
    font: 11Px SourceHanSansCN-Bold, Arial, sans-serif;
    letter-spacing: 0.12em;
    cursor: pointer;
    appearance: none;
    outline: none;
    transition: background-color 0.18s ease, color 0.18s ease;
    &:hover{ background: #14191c; border-color: #14191c; color: #fff; }
    &:focus, &:focus-visible{ outline: none; }
    &:active{ transform: translateY(1Px); }
  }
  .bd-scroll{
    position: relative;
    z-index: 1;
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: 18Px 22Px 24Px;
    &::-webkit-scrollbar{ width: 5Px; }
    &::-webkit-scrollbar-thumb{ background: rgba(20, 25, 28, 0.22); border-radius: 2Px; }
  }
  .bd-hero{
    width: 100%;
    overflow: hidden;
    border: 1Px solid rgba(0, 0, 0, 0.12);
    background: #e9eef2;
    box-shadow: 0 12Px 28Px rgba(0, 0, 0, 0.16);
    img{
      display: block;
      width: 100%;
      aspect-ratio: 720 / 280;
      object-fit: cover;
    }
  }
  .bd-body{
    display: flex;
    align-items: flex-start;
    gap: 18Px;
    margin-top: 18Px;
  }
  .bd-cover{
    flex: 0 0 128Px;
    width: 128Px;
    height: 128Px;
    padding: 5Px;
    box-sizing: border-box;
    background: rgba(255, 255, 255, 0.55);
    border: 1Px solid rgba(0, 0, 0, 0.12);
    box-shadow: 0 10Px 24Px rgba(0, 0, 0, 0.16);
    img{ display: block; width: 100%; height: 100%; object-fit: cover; }
  }
  .bd-main{ flex: 1 1 auto; min-width: 0; }
  .bd-label{
    display: inline-block;
    margin-bottom: 7Px;
    padding: 2Px 7Px;
    border: 1Px solid rgba(20, 25, 28, 0.2);
    font-size: 9Px;
    letter-spacing: 0.18em;
    color: rgba(20, 25, 28, 0.56);
  }
  .bd-title{
    font-size: 24Px;
    line-height: 1.28;
    font-weight: 700;
    letter-spacing: 0.02em;
    color: #14191c;
    overflow-wrap: anywhere;
  }
  .bd-sub{
    margin-top: 6Px;
    font-size: 12Px;
    line-height: 1.5;
    color: rgba(20, 25, 28, 0.58);
  }
  .bd-meta{
    display: flex;
    flex-wrap: wrap;
    gap: 8Px;
    margin-top: 11Px;
  }
  .bd-meta-item{
    padding: 3Px 8Px;
    background: rgba(255, 255, 255, 0.42);
    border: 1Px solid rgba(0, 0, 0, 0.12);
    font-size: 10Px;
    line-height: 1.45;
    color: rgba(20, 25, 28, 0.62);
    b{ margin-right: 5Px; color: #14191c; font-weight: 700; }
  }
  .bd-desc{
    margin: 12Px 0 0;
    font-size: 11.5Px;
    line-height: 1.72;
    color: rgba(20, 25, 28, 0.62);
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .bd-status{
    margin-top: 10Px;
    font-size: 11Px;
    letter-spacing: 0.08em;
    color: rgba(20, 25, 28, 0.52);
  }
  .bd-tracks{
    margin-top: 22Px;
    padding-top: 15Px;
    border-top: 1Px solid rgba(0, 0, 0, 0.12);
  }
  .bd-tracks-title{
    display: flex;
    align-items: baseline;
    gap: 10Px;
    margin-bottom: 8Px;
    font-size: 11Px;
    letter-spacing: 0.18em;
    color: #14191c;
    small{
      font: 9Px Geometos, Arial, sans-serif;
      letter-spacing: 0.16em;
      color: rgba(20, 25, 28, 0.4);
    }
  }
  .bd-tracks-grid{
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    column-gap: 24Px;
  }
  .bd-track{
    display: flex;
    align-items: center;
    gap: 10Px;
    min-width: 0;
    padding: 7Px 0;
    border-bottom: 1Px solid rgba(0, 0, 0, 0.08);
    font-size: 11Px;
  }
  .bd-track-index{
    flex: 0 0 18Px;
    font: 10Px Bender-Bold, Arial, sans-serif;
    color: rgba(20, 25, 28, 0.38);
  }
  .bd-track-name{
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: rgba(20, 25, 28, 0.86);
  }
  .bd-track-artist{
    flex: 0 1 34%;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10Px;
    text-align: right;
    color: rgba(20, 25, 28, 0.46);
  }
  .bd-foot{
    flex: 0 0 auto;
    position: relative;
    z-index: 2;
    padding: 14Px 22Px 18Px;
    border-top: 1Px solid rgba(0, 0, 0, 0.1);
    background: rgba(255, 255, 255, 0.52);
    backdrop-filter: blur(18Px) saturate(1.1);
  }
  .bd-actions{
    display: flex;
    flex-wrap: wrap;
    gap: 10Px;
  }
  .bd-btn{
    padding: 9Px 20Px;
    background: transparent;
    border: 1Px solid rgba(20, 25, 28, 0.56);
    border-radius: 0;
    color: rgba(20, 25, 28, 0.86);
    font: 11Px SourceHanSansCN-Bold, Arial, sans-serif;
    letter-spacing: 0.12em;
    cursor: pointer;
    appearance: none;
    outline: none;
    transition: background-color 0.18s ease, color 0.18s ease, opacity 0.18s ease;
    &:hover{ background: #14191c; border-color: #14191c; color: #fff; }
    &:focus, &:focus-visible{ outline: none; }
    &:active{ transform: translateY(1Px); }
  }
  .bd-btn--primary{
    background: #14191c;
    border-color: #14191c;
    color: #fff;
    &:hover{ background: #14191c; border-color: #14191c; color: #fff; opacity: 0.86; }
  }

  @media (max-width: 680Px){
    .banner-detail-card{
      width: calc(100vw - 32Px);
    }
    .bd-head{
      padding: 16Px 16Px 12Px;
    }
    .bd-scroll{
      padding: 14Px 16Px 18Px;
    }
    .bd-foot{
      padding: 12Px 16Px 14Px;
    }
    .bd-cover{
      flex-basis: 96Px;
      width: 96Px;
      height: 96Px;
    }
    .bd-title{
      font-size: 20Px;
    }
    .bd-tracks-grid{
      grid-template-columns: 1fr;
    }
  }

  .banner-detail-enter-active,
  .banner-detail-leave-active{
    transition: opacity 0.2s ease;
    .banner-detail-card{ transition: transform 0.24s cubic-bezier(0.22, 0.8, 0.24, 1); }
  }
  .banner-detail-enter-from,
  .banner-detail-leave-to{
    opacity: 0;
    .banner-detail-card{ transform: translateY(12Px) scale(0.985); }
  }
</style>
