<script setup>
  import { ref, computed, watch, onMounted } from 'vue'
  import { useRouter } from 'vue-router'
  import { storeToRefs } from 'pinia'
  import { usePlayerStore } from '../store/playerStore'
  import { songTime2, addToList, addSong, normalizeLyricPayload } from '../utils/player'
  import { getSongsDetail, getLyric } from '../api/song'
  import { getAlbumDetail } from '../api/album'
  import { getArtistTopSong, getArtistDetail } from '../api/artist'
  import { getMusicComments, likeComment, postComment } from '../api/comment'
  import { useUserStore } from '../store/userStore'
  import { noticeOpen } from '../utils/dialog'
  import { formatCommentText } from '../utils/commentText'

  const props = defineProps({
    active: { type: Boolean, default: true },
  })

  const router = useRouter()
  const playerStore = usePlayerStore()
  const userStore = useUserStore()
  const { songList, currentIndex, songId } = storeToRefs(playerStore)

  const currentSong = computed(() => (songList.value && songList.value[currentIndex.value]) || {})

  const detailSong = ref(null)
  const albumInfo = ref(null)
  const albumSongs = ref([])
  const credits = ref([])
  const artistAvatars = ref({})
  const comments = ref([])
  const hotComments = ref([])
  const commentTotal = ref(0)
  const commentMore = ref(false)
  const commentLoading = ref(false)
  const commentSending = ref(false)
  const commentText = ref('')
  const loading = ref(false)

  const song = computed(() => detailSong.value || currentSong.value)

  const cover = (url, size = 200) => {
    if (!url) return ''
    return url.includes('?') ? url : url + '?param=' + size + 'y' + size
  }

  const artists = computed(() => {
    const list = song.value.ar || song.value.artists || []
    return list.filter(Boolean).map(a => ({ id: a.id, name: a.name }))
  })
  const artistText = computed(() => artists.value.map(a => a.name).join(' / ') || '未知歌手')
  const albumName = computed(() => (song.value.al && song.value.al.name) || (song.value.album && song.value.album.name) || '')
  const albumId = computed(() => (song.value.al && song.value.al.id) || (song.value.album && song.value.album.id) || 0)
  const coverUrl = computed(() => {
    if (song.value.type == 'local') return playerStore.localBase64Img || ''
    return cover((song.value.al && song.value.al.picUrl) || (song.value.album && song.value.album.picUrl), 400)
  })
  const duration = computed(() => songTime2(song.value.dt ? Math.round(song.value.dt / 1000) : (playerStore.time || 0)))

  const formatDate = (ms) => {
    if (!ms || ms <= 0) return ''
    const d = new Date(ms)
    const mm = String(d.getMonth() + 1).padStart(2, '0')
    const dd = String(d.getDate()).padStart(2, '0')
    return d.getFullYear() + '-' + mm + '-' + dd
  }

  const publishTime = computed(() => {
    return formatDate(song.value.publishTime || (albumInfo.value && albumInfo.value.publishTime))
  })

  const metaLine = computed(() => [duration.value, publishTime.value].filter(Boolean).join(' · '))

  const related = computed(() => {
    return albumSongs.value
      .filter(item => item && item.id != currentSong.value.id)
      .slice(0, 8)
  })

  // 歌词头部的「作词: xxx / 作曲: xxx」即为制作信息
  const parseCredits = (text) => {
    if (!text) return []
    const out = []
    for (const raw of text.split('\n')) {
      const line = raw.replace(/\[\d{1,2}:\d{1,2}(?:[.:]\d{1,3})?\]/g, '').trim()
      if (!line || line.startsWith('{') || line.length > 60) continue
      if (!/^[^:：]{1,12}[:：]\s*\S/.test(line)) continue
      if (out.includes(line)) continue
      out.push(line)
      if (out.length >= 12) break
    }
    return out
  }

  const formatCommentTime = (ms) => {
    if (!ms) return ''
    const diff = Date.now() - ms
    if (diff < 60000) return '刚刚'
    if (diff < 3600000) return Math.floor(diff / 60000) + ' 分钟前'
    if (diff < 86400000) return Math.floor(diff / 3600000) + ' 小时前'
    if (diff < 86400000 * 30) return Math.floor(diff / 86400000) + ' 天前'
    return formatDate(ms)
  }

  const loadComments = async (reset = true) => {
    const base = currentSong.value
    if (!base || !base.id || base.type == 'local') {
      comments.value = []
      hotComments.value = []
      commentTotal.value = 0
      commentMore.value = false
      return
    }
    if (commentLoading.value) return
    commentLoading.value = true
    try {
      const offset = reset ? 0 : comments.value.length
      const res = await getMusicComments({ id: base.id, limit: 20, offset })
      if (reset) {
        hotComments.value = (res && res.hotComments) || []
        comments.value = (res && res.comments) || []
      } else {
        comments.value = comments.value.concat((res && res.comments) || [])
      }
      commentTotal.value = (res && res.total) || 0
      commentMore.value = !!(res && res.more)
    } catch (_) {}
    commentLoading.value = false
  }

  const submitComment = async () => {
    const content = commentText.value.trim()
    if (!content || commentSending.value) return
    if (!userStore.user) { noticeOpen('请先登录后再评论', 2); return }
    commentSending.value = true
    try {
      await postComment({ id: currentSong.value.id, content })
      commentText.value = ''
      await loadComments()
      noticeOpen('评论已发布', 2)
    } catch (_) {}
    commentSending.value = false
  }

  const toggleCommentLike = async (item) => {
    if (!userStore.user) { noticeOpen('请先登录后再点赞', 2); return }
    const target = !item.liked
    try {
      await likeComment({ id: currentSong.value.id, cid: item.commentId, like: target })
      item.liked = target
      item.likedCount = Math.max(0, (Number(item.likedCount) || 0) + (target ? 1 : -1))
    } catch (_) {}
  }

  const load = async () => {
    const base = currentSong.value
    if (!base || !base.id) return
    detailSong.value = null
    albumInfo.value = null
    albumSongs.value = []
    credits.value = []
    artistAvatars.value = {}
    if (base.type == 'local') return

    loading.value = true
    try {
      const res = await getSongsDetail([base.id])
      const full = res && res.songs && res.songs[0]
      if (full) detailSong.value = { ...base, ...full }
    } catch (_) {}

    const alid = albumId.value
    if (alid) {
      try {
        const res = await getAlbumDetail({ id: alid })
        if (res && res.album) albumInfo.value = res.album
        if (res && Array.isArray(res.songs)) albumSongs.value = res.songs
      } catch (_) {}
    }

    // 单曲专辑往往只有 1 首，用歌手热门歌曲补齐相关推荐
    if (albumSongs.value.filter(item => item && item.id != base.id).length < 6) {
      const firstArtist = (detailSong.value || base).ar && (detailSong.value || base).ar[0]
      if (firstArtist && firstArtist.id) {
        try {
          const res = await getArtistTopSong({ id: firstArtist.id })
          const extra = (res && res.songs) || []
          const seen = new Set(albumSongs.value.map(item => item.id))
          for (const item of extra) {
            if (!item || seen.has(item.id)) continue
            seen.add(item.id)
            albumSongs.value.push(item)
          }
        } catch (_) {}
      }
    }

    try {
      const lyricRes = normalizeLyricPayload(await getLyric(base.id))
      credits.value = parseCredits(lyricRes && lyricRes.lrc && lyricRes.lrc.lyric)
    } catch (_) {}

    // 歌手头像：/artists 接口才有 picUrl，播放列表里的 ar 通常不带图
    const avatarMap = {}
    await Promise.all(artists.value.slice(0, 5).map(async (artist) => {
      if (!artist.id) return
      try {
        const res = await getArtistDetail({ id: artist.id })
        const info = (res && res.artist) || {}
        const pic = info.picUrl || info.avatar || ''
        if (pic) avatarMap[artist.id] = pic
      } catch (_) {}
    }))
    artistAvatars.value = avatarMap

    loading.value = false
    if (props.active) loadComments()
  }

  onMounted(() => { if (props.active) load() })
  watch(() => props.active, (on) => { if (on) load() })
  watch(songId, () => { if (props.active) load() })

  const close = () => { playerStore.songDetailShow = false }

  const openLibraryPage = (path) => {
    // 播放页是全屏覆盖层：只改路由而不退出播放页，目标页面会被播放页挡住，
    // 表现成「点了专辑/歌手没反应」。与 Player.vue 的专辑/歌手入口保持一致。
    router.push(path)
    playerStore.widgetState = true
    playerStore.lyricShow = false
    playerStore.playlistWidgetShow = false
    playerStore.forbidLastRouter = true
    if (playerStore.videoIsPlaying) playerStore.videoIsPlaying = false
    close()
  }

  const toAlbum = () => {
    if (!albumId.value) return
    openLibraryPage('/mymusic/album/' + albumId.value)
  }

  const toArtist = (id) => {
    if (!id) return
    openLibraryPage('/mymusic/artist/' + id)
  }

  const playRelated = (item, index) => {
    if (!albumSongs.value.length) return
    addToList('songDetail', albumSongs.value, currentSong.value.id)
    addSong(item.id, index, true)
  }
</script>

<template>
  <div class="song-detail">
    <div class="detail-top">
      <button class="detail-back" @click="close">
        <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
        歌曲详情
      </button>
    </div>

    <div class="detail-scroll">
      <!-- 歌曲信息卡 -->
      <div class="info-card">
        <div class="info-cover-box">
          <img class="info-cover" :src="coverUrl" alt="">
        </div>
        <div class="info-text">
          <div class="info-name" :title="song.name || song.localName">{{ song.name || song.localName }}</div>
          <div class="info-artist">{{ artistText }}</div>
          <div class="info-album">{{ albumName || '未知专辑' }}</div>
          <div class="info-meta" v-if="metaLine">{{ metaLine }}</div>
        </div>
      </div>

      <!-- 专辑 -->
      <section class="detail-section">
        <div class="section-title">专辑</div>
        <div class="section-card">
          <div class="album-row" :class="{ 'row-clickable': albumId }" @click="toAlbum">
            <img class="album-thumb" :src="coverUrl" alt="">
            <div class="album-text">
              <div class="row-name">{{ albumName || '暂无专辑信息' }}</div>
              <div class="row-sub">{{ [albumInfo && albumInfo.artist && albumInfo.artist.name, publishTime].filter(Boolean).join(' · ') }}</div>
            </div>
            <span class="row-chevron" v-if="albumId">›</span>
          </div>
        </div>
      </section>

      <!-- 歌手 -->
      <section class="detail-section" v-if="artists.length">
        <div class="section-title">歌手</div>
        <div class="section-card">
          <div
            class="artist-row"
            :class="{ 'row-clickable': artist.id }"
            v-for="(artist, index) in artists"
            :key="index"
            @click="toArtist(artist.id)"
          >
            <div class="artist-avatar">
              <img v-if="artistAvatars[artist.id]" :src="cover(artistAvatars[artist.id], 120)" alt="">
              <span v-else>{{ (artist.name || '?').slice(0, 1) }}</span>
            </div>
            <div class="row-name">{{ artist.name }}</div>
            <span class="row-chevron" v-if="artist.id">›</span>
          </div>
        </div>
      </section>

      <!-- 制作团队 -->
      <section class="detail-section">
        <div class="section-title">制作团队</div>
        <div class="section-card">
          <div class="credits" v-if="credits.length">
            <div class="credit-line" v-for="(line, index) in credits" :key="index">{{ line }}</div>
          </div>
          <div class="empty-hint" v-else>{{ loading ? '加载中…' : '暂无制作信息' }}</div>
        </div>
      </section>

      <!-- 相关推荐 -->
      <section class="detail-section">
        <div class="section-title">相关推荐</div>
        <div class="section-card">
          <div class="related" v-if="related.length">
            <div class="related-item" v-for="(item, index) in related" :key="item.id" @click="playRelated(item, index)">
              <img class="related-cover" :src="cover(item.al && item.al.picUrl, 200)" alt="">
              <div class="related-name" :title="item.name">{{ item.name }}</div>
              <div class="related-artist">{{ (item.ar || []).map(a => a.name).join(' / ') }}</div>
            </div>
          </div>
          <div class="empty-hint" v-else>{{ loading ? '加载中…' : '暂无相关推荐' }}</div>
        </div>
      </section>

      <!-- 评论区 -->
      <section class="detail-section">
        <div class="section-title">评论<span v-if="commentTotal" class="comment-count">({{ commentTotal }})</span></div>
        <div class="section-card">
          <div class="comment-compose">
            <textarea
              class="comment-input"
              v-model="commentText"
              rows="2"
              maxlength="140"
              placeholder="说点什么…"
              @keydown.ctrl.enter="submitComment"
            ></textarea>
            <div class="comment-compose-bar">
              <span class="comment-hint">Ctrl + Enter 发送</span>
              <button class="comment-send" :disabled="commentSending || !commentText.trim()" @click="submitComment">
                {{ commentSending ? '发送中…' : '发布' }}
              </button>
            </div>
          </div>

          <div class="empty-hint" v-if="commentLoading && !comments.length && !hotComments.length">加载中…</div>
          <template v-else>
            <template v-if="hotComments.length">
              <div class="comment-subtitle">精彩评论</div>
              <div class="comment-item" v-for="item in hotComments" :key="'hot-' + item.commentId">
                <div class="comment-avatar">
                  <img v-if="item.user && item.user.avatarUrl" :src="cover(item.user.avatarUrl, 80)" alt="">
                  <span v-else>{{ ((item.user && item.user.nickname) || '?').slice(0, 1) }}</span>
                </div>
                <div class="comment-body">
                  <div class="comment-nickname">{{ (item.user && item.user.nickname) || '匿名用户' }}</div>
                  <div class="comment-text">{{ formatCommentText(item.content) }}</div>
                  <div class="comment-quote" v-if="item.beReplied && item.beReplied.length">
                    <span class="comment-quote-name">@{{ item.beReplied[0].user && item.beReplied[0].user.nickname }}</span>
                    {{ formatCommentText(item.beReplied[0].content) }}
                  </div>
                  <div class="comment-foot">
                    <span class="comment-time">{{ formatCommentTime(item.time) }}</span>
                    <button class="comment-like" :class="{ liked: item.liked }" @click="toggleCommentLike(item)">
                      <svg viewBox="0 0 24 24" width="12" height="12" aria-hidden="true"><path d="M12 20s-7-4.35-7-9.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 7 3.5C19 15.65 12 20 12 20z" :fill="item.liked ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>
                      {{ item.likedCount || 0 }}
                    </button>
                  </div>
                </div>
              </div>
            </template>

            <template v-if="comments.length">
              <div class="comment-subtitle">最新评论</div>
              <div class="comment-item" v-for="item in comments" :key="item.commentId">
                <div class="comment-avatar">
                  <img v-if="item.user && item.user.avatarUrl" :src="cover(item.user.avatarUrl, 80)" alt="">
                  <span v-else>{{ ((item.user && item.user.nickname) || '?').slice(0, 1) }}</span>
                </div>
                <div class="comment-body">
                  <div class="comment-nickname">{{ (item.user && item.user.nickname) || '匿名用户' }}</div>
                  <div class="comment-text">{{ formatCommentText(item.content) }}</div>
                  <div class="comment-quote" v-if="item.beReplied && item.beReplied.length">
                    <span class="comment-quote-name">@{{ item.beReplied[0].user && item.beReplied[0].user.nickname }}</span>
                    {{ formatCommentText(item.beReplied[0].content) }}
                  </div>
                  <div class="comment-foot">
                    <span class="comment-time">{{ formatCommentTime(item.time) }}</span>
                    <button class="comment-like" :class="{ liked: item.liked }" @click="toggleCommentLike(item)">
                      <svg viewBox="0 0 24 24" width="12" height="12" aria-hidden="true"><path d="M12 20s-7-4.35-7-9.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 7 3.5C19 15.65 12 20 12 20z" :fill="item.liked ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>
                      {{ item.likedCount || 0 }}
                    </button>
                  </div>
                </div>
              </div>
            </template>

            <div class="comment-loadmore" v-if="commentMore">
              <button :disabled="commentLoading" @click="loadComments(false)">{{ commentLoading ? '加载中…' : '加载更多评论' }}</button>
            </div>
            <div class="empty-hint" v-if="!comments.length && !hotComments.length">暂无评论</div>
          </template>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped lang="scss">
  .song-detail{
    height: 100%;
    text-align: left;
    display: flex;
    flex-direction: column;
    min-height: 0;
    .detail-top{
      flex: 0 0 auto;
      padding: 0 0 1.4vh;
    }
    .detail-back{
      display: inline-flex;
      align-items: center;
      gap: 6Px;
      padding: 5Px 12Px 5Px 8Px;
      border: 1Px solid rgba(0, 0, 0, 0.72);
      border-radius: 0;
      background: transparent;
      color: rgba(0, 0, 0, 0.82);
      font-family: SourceHanSansCN-Bold;
      font-size: 11Px;
      letter-spacing: 0.12em;
      cursor: pointer;
      transition: 0.18s;
      &:hover{ background: rgba(0, 0, 0, 0.86); border-color: rgba(0, 0, 0, 0.86); color: #fff; }
      &:focus, &:focus-visible{ outline: none; }
    }
    .detail-scroll{
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      overflow-x: hidden;
      padding-right: 6Px;
      &::-webkit-scrollbar{ width: 4Px; }
      &::-webkit-scrollbar-thumb{ background: rgba(0, 0, 0, 0.14); border-radius: 999Px; }
    }
  }

  .info-card{
    display: flex;
    gap: 14Px;
    padding: 14Px;
    background: rgba(255, 255, 255, 0.42);
    border: 1Px solid rgba(0, 0, 0, 0.06);
    .info-cover-box{
      flex: 0 0 auto;
      width: 94Px;
      height: 94Px;
      padding: 4Px;
      background: rgba(255, 255, 255, 0.5);
      border: 1Px solid rgba(0, 0, 0, 0.06);
      box-shadow: 0 6Px 18Px rgba(0, 0, 0, 0.14);
    }
    .info-cover{ width: 100%; height: 100%; object-fit: cover; }
    .info-text{ min-width: 0; display: flex; flex-direction: column; }
    .info-name{
      font-family: SourceHanSansCN-Bold;
      font-size: 18Px;
      line-height: 1.25;
      color: #0a0a0a;
      display: -webkit-box;
      -webkit-line-clamp: 2;
      -webkit-box-orient: vertical;
      overflow: hidden;
    }
    .info-artist{
      margin-top: 6Px;
      font-size: 11Px;
      color: #707070;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .info-album{
      margin-top: 3Px;
      font-size: 10Px;
      color: #707070;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .info-meta{ margin-top: 8Px; font-size: 10Px; color: #707070; }
  }

  .detail-section{
    margin-top: 18Px;
    text-align: left;
    .section-title{
      text-align: left;
      padding: 0 4Px 6Px;
      font-family: SourceHanSansCN-Bold;
      font-size: 12Px;
      letter-spacing: 2Px;
      color: #0a0a0a;
    }
    .section-card{
      padding: 12Px;
      background: rgba(255, 255, 255, 0.4);
      border: 1Px solid rgba(0, 0, 0, 0.06);
    }
  }

  .row-clickable{ cursor: pointer; transition: 0.18s; &:hover{ background: rgba(0, 0, 0, 0.03); } }
  .row-name{
    font-family: SourceHanSansCN-Bold;
    font-size: 13Px;
    color: #0a0a0a;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-sub{
    margin-top: 3Px;
    font-size: 10Px;
    color: #707070;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-chevron{ margin-left: auto; color: #707070; font-size: 16Px; line-height: 1; }

  .album-row{
    display: flex;
    align-items: center;
    gap: 12Px;
    margin: -6Px;
    padding: 6Px;
  }
  .album-thumb{ flex: 0 0 auto; width: 48Px; height: 48Px; object-fit: cover; box-shadow: 0 4Px 12Px rgba(0, 0, 0, 0.16); }
  .album-text{ min-width: 0; flex: 1 1 auto; }

  .artist-row{
    display: flex;
    align-items: center;
    gap: 10Px;
    margin: -6Px;
    padding: 6Px;
    & + .artist-row{ margin-top: 2Px; }
  }
  .artist-avatar{
    flex: 0 0 auto;
    width: 40Px;
    height: 40Px;
    border-radius: 50%;
    overflow: hidden;
    background: rgba(0, 0, 0, 0.06);
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: SourceHanSansCN-Bold;
    font-size: 14Px;
    color: #707070;
    img{ width: 100%; height: 100%; object-fit: cover; display: block; }
  }

  .credits{ display: flex; flex-direction: column; gap: 3Px; }
  .credit-line{ font-size: 11Px; line-height: 1.5; color: #707070; }
  .empty-hint{ font-size: 11Px; color: #707070; }

  .related{
    display: flex;
    gap: 10Px;
    overflow-x: auto;
    padding-bottom: 4Px;
    &::-webkit-scrollbar{ height: 4Px; }
    &::-webkit-scrollbar-thumb{ background: rgba(0, 0, 0, 0.14); border-radius: 999Px; }
  }
  .related-item{
    flex: 0 0 auto;
    width: 100Px;
    cursor: pointer;
    transition: 0.18s;
    &:hover{ transform: translateY(-2Px); }
  }
  .related-cover{ width: 100Px; height: 100Px; object-fit: cover; display: block; box-shadow: 0 4Px 12Px rgba(0, 0, 0, 0.14); }
  .related-name{
    margin-top: 5Px;
    font-family: SourceHanSansCN-Bold;
    font-size: 11Px;
    color: #0a0a0a;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .related-artist{
    margin-top: 1Px;
    font-size: 9Px;
    color: #707070;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* 评论区 */
  .comment-count{
    margin-left: 4Px;
    font-family: SourceHanSansCN-Bold;
    font-size: 11Px;
    letter-spacing: 0;
    color: #707070;
  }
  .comment-compose{
    margin-bottom: 12Px;
  }
  /* 与项目其它输入一致：透明底 + 单条下划线，不使用大色块 */
  .comment-input{
    width: 100%;
    box-sizing: border-box;
    resize: none;
    border: none;
    border-bottom: 1Px solid rgba(0, 0, 0, 0.18);
    background: transparent;
    padding: 6Px 2Px;
    font-family: inherit;
    font-size: 12.5Px;
    line-height: 1.5;
    color: #0a0a0a;
    outline: none;
    transition: border-color 0.2s;
    &::placeholder{ color: #9a9a9a; letter-spacing: 0.04em; }
    &:focus{ border-bottom-color: rgba(0, 0, 0, 0.62); }
  }
  .comment-compose-bar{
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 8Px;
  }
  .comment-hint{ font-size: 10Px; letter-spacing: 0.06em; color: #9a9a9a; }
  .comment-send{
    border: 1Px solid rgba(0, 0, 0, 0.72);
    border-radius: 0;
    background: transparent;
    color: rgba(0, 0, 0, 0.82);
    font-family: SourceHanSansCN-Bold;
    font-size: 10.5Px;
    letter-spacing: 0.12em;
    padding: 4Px 16Px;
    cursor: pointer;
    transition: 0.18s;
    outline: none;
    &:hover:not(:disabled){ background: rgba(0, 0, 0, 0.86); border-color: rgba(0, 0, 0, 0.86); color: #fff; }
    &:focus, &:focus-visible{ outline: none; }
    &:disabled{
      border-color: rgba(0, 0, 0, 0.16);
      color: rgba(0, 0, 0, 0.28);
      background: transparent;
      cursor: default;
    }
  }
  .comment-subtitle{
    margin: 14Px 0 8Px;
    font-family: SourceHanSansCN-Bold;
    font-size: 11Px;
    letter-spacing: 0.12em;
    color: #707070;
  }
  .comment-item{
    display: flex;
    gap: 10Px;
    padding: 8Px 0;
    & + .comment-item{ border-top: 1Px solid rgba(0, 0, 0, 0.05); }
  }
  .comment-avatar{
    flex: 0 0 auto;
    width: 30Px;
    height: 30Px;
    border-radius: 50%;
    overflow: hidden;
    background: rgba(0, 0, 0, 0.06);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12Px;
    color: #707070;
    img{ width: 100%; height: 100%; object-fit: cover; display: block; }
  }
  .comment-body{ flex: 1 1 auto; min-width: 0; }
  .comment-nickname{
    font-family: SourceHanSansCN-Bold;
    font-size: 11Px;
    color: rgba(0, 0, 0, 0.55);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .comment-text{
    margin-top: 3Px;
    font-size: 12.5Px;
    line-height: 1.55;
    color: #0a0a0a;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .comment-quote{
    margin-top: 6Px;
    padding: 6Px 8Px;
    background: rgba(0, 0, 0, 0.04);
    font-size: 11Px;
    line-height: 1.5;
    color: #707070;
    word-break: break-word;
  }
  .comment-quote-name{ color: rgba(0, 0, 0, 0.55); }
  .comment-foot{
    margin-top: 6Px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .comment-time{ font-size: 10Px; color: #9a9a9a; }
  .comment-like{
    display: inline-flex;
    align-items: center;
    gap: 4Px;
    border: none;
    border-radius: 0;
    background: none;
    padding: 0;
    font-size: 10Px;
    color: #9a9a9a;
    cursor: pointer;
    transition: 0.2s;
    outline: none;
    &:hover{ color: rgba(0, 0, 0, 0.6); }
    &:focus, &:focus-visible{ outline: none; }
    &.liked{ color: #e04b4b; }
  }
  .comment-loadmore{
    margin-top: 12Px;
    text-align: center;
    button{
      border: 1Px solid rgba(0, 0, 0, 0.55);
      border-radius: 0;
      background: transparent;
      font-family: SourceHanSansCN-Bold;
      font-size: 10.5Px;
      letter-spacing: 0.1em;
      color: rgba(0, 0, 0, 0.72);
      padding: 5Px 16Px;
      cursor: pointer;
      transition: 0.18s;
      outline: none;
      &:hover:not(:disabled){ background: rgba(0, 0, 0, 0.86); border-color: rgba(0, 0, 0, 0.86); color: #fff; }
      &:focus, &:focus-visible{ outline: none; }
      &:disabled{ border-color: rgba(0, 0, 0, 0.16); color: rgba(0, 0, 0, 0.28); cursor: default; }
    }
  }
</style>
