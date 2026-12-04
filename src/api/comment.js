import request from '../utils/request'

/**
 * 歌曲评论
 * 必选参数 : id : 歌曲 id
 * 可选参数 : limit : 取出评论数量, offset : 偏移数量 (用于分页), before : 分页参数（上一页最后一条的时间）
 */
export function getMusicComments({ id, limit = 20, offset = 0, before = '' }) {
    return request({
        url: '/comment/music',
        method: 'get',
        params: {
            id,
            limit,
            offset,
            ...(before ? { before } : {}),
        },
    })
}

/**
 * 点赞 / 取消点赞评论
 * @param {number} id 歌曲 id
 * @param {number} cid 评论 id
 * @param {boolean} like true 点赞, false 取消
 * @param {number} type 0 歌曲, 1 MV, 2 歌单, 3 专辑, 4 电台, 5 视频, 6 动态
 */
export function likeComment({ id, cid, like = true, type = 0 }) {
    return request({
        url: '/comment/like',
        method: 'get',
        params: {
            id,
            cid,
            t: like ? 1 : 0,
            type,
        },
    })
}

/**
 * 发表评论
 * 必选参数 : t : 1 发送, type : 0 歌曲, id : 歌曲 id, content : 评论内容
 */
export function postComment({ id, content, type = 0 }) {
    return request({
        url: '/comment',
        method: 'post',
        params: {
            t: 1,
            type,
            id,
            content,
        },
    })
}

/**
 * MV 评论（与歌曲评论同一套数据结构）
 * 必选参数 : mvid : MV id
 */
export function getMvComments({ id, limit = 20, offset = 0, before = '' }) {
    return request({
        url: '/comment/mv',
        method: 'get',
        params: {
            id,
            limit,
            offset,
            ...(before ? { before } : {}),
        },
    })
}
