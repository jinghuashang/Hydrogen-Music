<script setup>
  import { ref, computed, watch, onActivated, onDeactivated } from 'vue'
  import { useRoute, useRouter } from 'vue-router'
  import { getMVDetail, getMVUrl } from '../api/mv'
  import { getMvComments, likeComment } from '../api/comment'
  import { pauseMusic } from '../utils/player'
  import { usePlayerStore } from '../store/playerStore'
  import { useUserStore } from '../store/userStore'
  import { noticeOpen } from '../utils/dialog'
  import { formatCommentText } from '../utils/commentText'

  const route = useRoute()
  const router = useRouter()
  const playerStore = usePlayerStore()
  const userStore = useUserStore()

  const mvId = computed(() => Number(route.params.id) || 0)
  const detail = ref(null)
  const url = ref('')
  const loading = ref(true)
  const errorMsg = ref('')

  const comments = ref([])
  const hotComments = ref([])
  const commentTotal = ref(0)
  const commentMore = ref(false)
  const commentLoading = ref(false)

  // 进入 MV 页先让主界面露出（否则全屏播放页会盖住），离开时恢复
  let previousWidgetState = null

  const cover = (u, size = 200) => (u ? (u.includes('?') ? u : u + '?param=' + size + 'y' + size) : '')

  const formatTime = (ms) => {
    if (!ms) return ''
    const diff = Date.now() - ms
    if (diff < 60000) return '刚刚'
    if (diff < 3600000) return Math.floor(diff / 60000) + ' 分钟前'
    if (diff < 86400000) return Math.floor(diff / 3600000) + ' 小时前'
    if (diff < 86400000 * 30) return Math.floor(diff / 86400000) + ' 天前'
    const d = new Date(ms)
    return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0')
  }

  const loadDetail = async () => {
    if (!mvId.value) return
    loading.value = true
    errorMsg.value = ''
    try {
      const res = await getMVDetail(mvId.value)
      const data = (res && res.data) || null
      detail.value = data
      if (!data) {
        errorMsg.value = 'MV 信息获取失败'
        loading.value = false
        return
      }
      const brs = (data.brs || []).slice().sort((a, b) => a.br - b.br)
      const preferred = brs.filter(b => b.br <= 1080).pop() || brs[brs.length - 1]
      const urlRes = await getMVUrl(mvId.value, preferred ? preferred.br : 1080)
      url.value = (urlRes && urlRes.data && urlRes.data.url) || ''
      if (!url.value) errorMsg.value = '该 MV 暂无可用播放地址'
    } catch (_) {
      errorMsg.value = 'MV 加载失败'
    }
    loading.value = false
  }

  const loadComments = async (reset = true) => {
    if (!mvId.value || commentLoading.value) return
    commentLoading.value = true
    try {
      const offset = reset ? 0 : comments.value.length
      const res = await getMvComments({ id: mvId.value, limit: 20, offset })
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

  const toggleLike = async (item) => {
    if (!userStore.user) { noticeOpen('请先登录后再点赞', 2); return }
    const target = !item.liked
    try {
      await likeComment({ id: mvId.value, cid: item.commentId, like: target, type: 1 })
      item.liked = target
      item.likedCount = Math.max(0, (Number(item.likedCount) || 0) + (target ? 1 : -1))
    } catch (_) {}
  }

  const goBack = () => {
    if (window.history.length > 1) router.back()
    else router.push('/')
  }

  // 页面被 keep-alive 缓存：用 activated/deactivated 处理进出，切换 MV 时靠 watch 重置
  onActivated(async () => {
    previousWidgetState = playerStore.widgetState
    playerStore.widgetState = true
    if (playerStore.playing) pauseMusic()
    await loadDetail()
    loadComments()
  })

  onDeactivated(() => {
    if (previousWidgetState !== null) playerStore.widgetState = previousWidgetState
    previousWidgetState = null
  })

  watch(mvId, (next, prev) => {
    if (!next || next === prev) return
    detail.value = null
    url.value = ''
    comments.value = []
    hotComments.value = []
    commentTotal.value = 0
    commentMore.value = false
    loadDetail()
    loadComments()
  })
</script>

<template>
  <div class="mv-page">
    <div class="mv-head">
      <button class="mv-back" @click="goBack">
        <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
        返回
      </button>
      <div class="mv-head-text">
        <div class="mv-title" :title="detail && detail.name">{{ loading ? 'MV' : (detail && detail.name) || 'MV' }}</div>
        <div class="mv-artist" v-if="detail">{{ detail.artistName || '' }}</div>
      </div>
    </div>

    <div class="mv-body">
      <div class="mv-stage">
        <video
          v-if="url"
          class="mv-video"
          :src="url"
          :poster="detail && detail.cover"
          controls
          autoplay
          playsinline
        ></video>
        <div class="mv-stage-tip" v-else>
          <span>{{ loading ? '正在加载 MV…' : (errorMsg || '暂无 MV') }}</span>
        </div>
      </div>

      <aside class="mv-comments">
        <div class="mv-comments-head">
          <span>评论</span>
          <span class="mv-comments-total" v-if="commentTotal">{{ commentTotal }}</span>
        </div>
        <div class="mv-comments-scroll">
          <div class="mv-empty" v-if="commentLoading && !comments.length && !hotComments.length">加载中…</div>
          <template v-else>
            <template v-if="hotComments.length">
              <div class="mv-comment-sub">精彩评论</div>
              <div class="mv-comment" v-for="item in hotComments" :key="'hot-' + item.commentId">
                <div class="mv-avatar">
                  <img v-if="item.user && item.user.avatarUrl" :src="cover(item.user.avatarUrl, 80)" alt="">
                  <span v-else>{{ ((item.user && item.user.nickname) || '?').slice(0, 1) }}</span>
                </div>
                <div class="mv-comment-body">
                  <div class="mv-nickname">{{ (item.user && item.user.nickname) || '匿名用户' }}</div>
                  <div class="mv-text">{{ formatCommentText(item.content) }}</div>
                  <div class="mv-foot">
                    <span class="mv-time">{{ formatTime(item.time) }}</span>
                    <button class="mv-like" :class="{ liked: item.liked }" @click="toggleLike(item)">
                      <svg viewBox="0 0 24 24" width="11" height="11" aria-hidden="true"><path d="M12 20s-7-4.35-7-9.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 7 3.5C19 15.65 12 20 12 20z" :fill="item.liked ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>
                      {{ item.likedCount || 0 }}
                    </button>
                  </div>
                </div>
              </div>
            </template>

            <template v-if="comments.length">
              <div class="mv-comment-sub">最新评论</div>
              <div class="mv-comment" v-for="item in comments" :key="item.commentId">
                <div class="mv-avatar">
                  <img v-if="item.user && item.user.avatarUrl" :src="cover(item.user.avatarUrl, 80)" alt="">
                  <span v-else>{{ ((item.user && item.user.nickname) || '?').slice(0, 1) }}</span>
                </div>
                <div class="mv-comment-body">
                  <div class="mv-nickname">{{ (item.user && item.user.nickname) || '匿名用户' }}</div>
                  <div class="mv-text">{{ formatCommentText(item.content) }}</div>
                  <div class="mv-foot">
                    <span class="mv-time">{{ formatTime(item.time) }}</span>
                    <button class="mv-like" :class="{ liked: item.liked }" @click="toggleLike(item)">
                      <svg viewBox="0 0 24 24" width="11" height="11" aria-hidden="true"><path d="M12 20s-7-4.35-7-9.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 7 3.5C19 15.65 12 20 12 20z" :fill="item.liked ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>
                      {{ item.likedCount || 0 }}
                    </button>
                  </div>
                </div>
              </div>
            </template>

            <div class="mv-more" v-if="commentMore">
              <button :disabled="commentLoading" @click="loadComments(false)">{{ commentLoading ? '加载中…' : '加载更多评论' }}</button>
            </div>
            <div class="mv-empty" v-if="!comments.length && !hotComments.length && !commentLoading">暂无评论</div>
          </template>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped lang="scss">
  .mv-page{
    height: 100%;
    display: flex;
    flex-direction: column;
    padding: 0 6Px 10Px;
    box-sizing: border-box;
    text-align: left;
  }
  .mv-head{
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: 12Px;
    padding: 4Px 0 12Px;
  }
  .mv-back{
    display: inline-flex;
    align-items: center;
    gap: 6Px;
    border: 1Px solid rgba(0, 0, 0, 0.72);
    border-radius: 0;
    padding: 5Px 12Px 5Px 8Px;
    background: transparent;
    color: rgba(0, 0, 0, 0.82);
    font-family: SourceHanSansCN-Bold;
    font-size: 11Px;
    letter-spacing: 0.12em;
    cursor: pointer;
    transition: 0.18s;
    outline: none;
    &:hover{ background: rgba(0, 0, 0, 0.86); border-color: rgba(0, 0, 0, 0.86); color: #fff; }
    &:focus, &:focus-visible{ outline: none; }
  }
  .mv-head-text{ min-width: 0; flex: 1 1 auto; display: flex; align-items: baseline; gap: 10Px; }
  .mv-title{
    font-family: SourceHanSansCN-Bold;
    font-size: 16Px;
    color: #0a0a0a;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mv-artist{
    font-size: 11Px;
    color: #707070;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mv-body{
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    gap: 12Px;
  }
  .mv-stage{
    flex: 3 1 0;
    min-width: 0;
    background: #000;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  .mv-video{
    width: 100%;
    height: 100%;
    max-height: 100%;
    object-fit: contain;
    background: #000;
  }
  .mv-stage-tip{
    color: rgba(255, 255, 255, 0.7);
    font-size: 12Px;
    letter-spacing: 0.08em;
  }
  .mv-comments{
    flex: 1 1 0;
    min-width: 220Px;
    max-width: 380Px;
    display: flex;
    flex-direction: column;
    background: rgba(255, 255, 255, 0.42);
    border: 1Px solid rgba(0, 0, 0, 0.06);
    min-height: 0;
  }
  .mv-comments-head{
    flex: 0 0 auto;
    display: flex;
    align-items: baseline;
    gap: 6Px;
    padding: 10Px 12Px;
    border-bottom: 1Px solid rgba(0, 0, 0, 0.06);
    font-family: SourceHanSansCN-Bold;
    font-size: 12Px;
    letter-spacing: 0.12em;
    color: #0a0a0a;
  }
  .mv-comments-total{ font-size: 10Px; letter-spacing: 0; color: #707070; }
  .mv-comments-scroll{
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 8Px 12Px 12Px;
    &::-webkit-scrollbar{ width: 4Px; }
    &::-webkit-scrollbar-thumb{ background: rgba(0, 0, 0, 0.14); border-radius: 999Px; }
  }
  .mv-comment-sub{
    margin: 8Px 0 4Px;
    font-family: SourceHanSansCN-Bold;
    font-size: 10Px;
    letter-spacing: 0.1em;
    color: #707070;
  }
  .mv-comment{
    display: flex;
    gap: 8Px;
    padding: 7Px 0;
    & + .mv-comment{ border-top: 1Px solid rgba(0, 0, 0, 0.05); }
  }
  .mv-avatar{
    flex: 0 0 auto;
    width: 26Px;
    height: 26Px;
    border-radius: 50%;
    overflow: hidden;
    background: rgba(0, 0, 0, 0.06);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11Px;
    color: #707070;
    img{ width: 100%; height: 100%; object-fit: cover; display: block; }
  }
  .mv-comment-body{ flex: 1 1 auto; min-width: 0; }
  .mv-nickname{
    font-family: SourceHanSansCN-Bold;
    font-size: 10.5Px;
    color: rgba(0, 0, 0, 0.55);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mv-text{
    margin-top: 2Px;
    font-size: 11.5Px;
    line-height: 1.5;
    color: #0a0a0a;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .mv-foot{
    margin-top: 4Px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .mv-time{ font-size: 9.5Px; color: #9a9a9a; }
  .mv-like{
    display: inline-flex;
    align-items: center;
    gap: 3Px;
    border: none;
    border-radius: 0;
    background: none;
    padding: 0;
    font-size: 9.5Px;
    color: #9a9a9a;
    cursor: pointer;
    transition: 0.2s;
    outline: none;
    &:hover{ color: rgba(0, 0, 0, 0.6); }
    &:focus, &:focus-visible{ outline: none; }
    &.liked{ color: #e04b4b; }
  }
  .mv-more{
    margin-top: 8Px;
    text-align: center;
    button{
      border: 1Px solid rgba(0, 0, 0, 0.55);
      border-radius: 0;
      background: transparent;
      font-family: SourceHanSansCN-Bold;
      font-size: 10.5Px;
      letter-spacing: 0.1em;
      color: rgba(0, 0, 0, 0.72);
      padding: 5Px 14Px;
      cursor: pointer;
      transition: 0.18s;
      outline: none;
      &:hover{ background: rgba(0, 0, 0, 0.86); border-color: rgba(0, 0, 0, 0.86); color: #fff; }
      &:focus, &:focus-visible{ outline: none; }
    }
  }
  .mv-empty{
    padding: 10Px 0;
    font-size: 10.5Px;
    color: #707070;
  }
</style>
