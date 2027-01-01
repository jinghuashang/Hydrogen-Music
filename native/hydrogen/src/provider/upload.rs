use super::*;
use crate::library;
use md5::{Digest, Md5};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

impl Provider {
    pub async fn upload(&self, file: &Path, cookie: &str) -> Result<Value> {
        self.upload_with_progress(file, cookie, None, None).await
    }

    pub(crate) async fn upload_with_progress(
        &self,
        file: &Path,
        cookie: &str,
        expected_size: Option<u64>,
        mut progress: Option<&mut (dyn FnMut(u64) + Send)>,
    ) -> Result<Value> {
        validate_cookie(cookie)?;
        if cookie.is_empty() {
            return Err("请先登录".into());
        }
        let path = file.to_owned();
        let track = tokio::task::spawn_blocking(move || library::read_track(&path))
            .await
            .map_err(|_| "无法解析音频")??;
        let name = file
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("无效的文件名")?;
        let mut input = tokio::fs::File::open(file)
            .await
            .map_err(|e| e.to_string())?;
        let size = input.metadata().await.map_err(|e| e.to_string())?.len();
        if size == 0 || size > 1024 * 1024 * 1024 {
            return Err("请选择 1 GiB 以内的非空音频文件".into());
        }
        if expected_size.is_some_and(|expected| expected != size) {
            return Err("文件大小已变化，请重新选择".into());
        }
        let mut hash = Md5::new();
        let mut buffer = vec![0; 128 * 1024];
        loop {
            let n = input.read(&mut buffer).await.map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        let mut q = Query::new()
            .cookie(cookie)
            .param("md5", &format!("{:x}", hash.finalize()))
            .param("filename", name)
            .param("fileSize", &size.to_string());
        let check = request(self.api.cloud_upload_token_check(&q)).await?.body;
        let token = request(self.api.cloud_upload_token_alloc(&q)).await?.body;
        let result = &token["result"];
        let resource = number(&result["resourceId"]);
        if resource == 0 {
            return Err("云端未分配音频资源".into());
        }
        if check["needUpload"] != false {
            let key = result["objectKey"].as_str().ok_or("未获得上传路径")?;
            let token = result["token"].as_str().ok_or("未获得上传许可")?;
            let mut url =
                Url::parse("https://nosup-hz1.127.net/jd-musicrep-privatecloud-audio-public/")
                    .map_err(|e| e.to_string())?;
            url.path_segments_mut()
                .map_err(|_| "无效的存储地址")?
                .pop_if_empty()
                .push(key);
            input.rewind().await.map_err(|e| e.to_string())?;
            let mut offset = 0;
            let mut context = String::new();
            let mut retries = 0;
            while offset < size {
                let len = (size - offset).min(4 * 1024 * 1024);
                let mut part = vec![0; len as usize];
                input
                    .read_exact(&mut part)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut target = url.clone();
                target
                    .query_pairs_mut()
                    .append_pair("offset", &offset.to_string())
                    .append_pair(
                        "complete",
                        if offset + len == size {
                            "true"
                        } else {
                            "false"
                        },
                    )
                    .append_pair("version", "1.0");
                if !context.is_empty() {
                    target.query_pairs_mut().append_pair("context", &context);
                }
                let result = self
                    .http
                    .post(target)
                    .timeout(Duration::from_secs(120))
                    .header("x-nos-token", token)
                    .header("Content-MD5", format!("{:x}", Md5::digest(&part)))
                    .header("Content-Type", "application/octet-stream")
                    .body(part)
                    .send()
                    .await
                    .and_then(reqwest::Response::error_for_status);
                // 桌面端只对暂时失败的同一分片补发，避免重试已提交的发布请求。
                let response = match result {
                    Ok(response) => response,
                    Err(e)
                        if progress.is_some()
                            && retries < 2
                            && (e.is_connect()
                                || e.is_timeout()
                                || e.status().is_some_and(|status| status.is_server_error())) =>
                    {
                        retries += 1;
                        tokio::time::sleep(Duration::from_millis(800 * retries)).await;
                        input
                            .seek(std::io::SeekFrom::Start(offset))
                            .await
                            .map_err(|e| e.to_string())?;
                        continue;
                    }
                    Err(_) => return Err("上传音频分片失败".into()),
                };
                retries = 0;
                offset += len;
                if offset < size {
                    let body: Value = response.json().await.map_err(|_| "上传分片响应无效")?;
                    context = body["context"]
                        .as_str()
                        .ok_or("缺少上传续传标识")?
                        .to_owned();
                }
                if let Some(report) = progress.as_mut() {
                    report(len);
                }
            }
        } else if let Some(report) = progress.as_mut() {
            // 已存在的云端资源直接进入写入阶段。
            report(size);
        }
        q = q
            .param("songId", &number(&check["songId"]).to_string())
            .param("resourceId", &resource.to_string())
            .param("song", &track.title)
            .param("artist", &track.artist())
            .param("album", &track.album)
            .param("bitrate", &track.bitrate.to_string());
        let info = request(self.api.cloud_upload_info(&q)).await?.body;
        let id = [&info["songId"], &info["songid"], &check["songId"]]
            .into_iter()
            .map(number)
            .find(|n| *n > 0)
            .ok_or("未取得云盘歌曲编号")?;
        let published = request(self.api.cloud_publish(&q.param("songId", &id.to_string())))
            .await?
            .body;
        if number(&published["code"]) != 200 {
            return Err("云盘发布失败".into());
        }
        Ok(json!({"code":200,"songId":id,"data":published["privateCloud"]}))
    }
}
