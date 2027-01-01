use egui::{
    load::{BytesLoadResult, BytesLoader, BytesPoll},
    Context,
};
use egui_extras::loaders::http_loader::EhttpLoader;
use std::sync::Arc;

pub(super) fn install(ctx: &Context) {
    // 沿用原加载器的 ID 和缓存，避免 install_image_loaders 再装一份 HTTP 加载器。
    ctx.add_bytes_loader(Arc::new(ArtworkHttp::default()));
    egui_extras::install_image_loaders(ctx);
    // 纹理上传后无需在内存中再保留整张专辑原图和解码副本。
    ctx.options_mut(|options| options.reduce_texture_memory = true);
}

#[derive(Default)]
struct ArtworkHttp(EhttpLoader);

// 网易云 CDN 经常返回 image/jpg，而解码器只识别标准的 image/jpeg。
fn normalize_mime(mime: &mut String) {
    if let Some(end) = mime.find(';') {
        mime.truncate(end);
    }
    mime.make_ascii_lowercase();
    if mime == "image/jpg" {
        *mime = "image/jpeg".into();
    }
}

impl BytesLoader for ArtworkHttp {
    fn id(&self) -> &str {
        self.0.id()
    }

    fn load(&self, ctx: &Context, uri: &str) -> BytesLoadResult {
        let mut result = self.0.load(ctx, uri)?;
        if let BytesPoll::Ready {
            mime: Some(mime), ..
        } = &mut result
        {
            normalize_mime(mime);
        }
        Ok(result)
    }

    fn forget(&self, uri: &str) {
        self.0.forget(uri);
    }

    fn forget_all(&self) {
        self.0.forget_all();
    }

    fn byte_size(&self) -> usize {
        self.0.byte_size()
    }

    fn has_pending(&self) -> bool {
        self.0.has_pending()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;

    #[test]
    fn cdn_headers_select_the_correct_cover_decoder() {
        for (header, expected) in [
            ("image/jpg", Some(ImageFormat::Jpeg)),
            ("IMAGE/JPG; charset=binary", Some(ImageFormat::Jpeg)),
            ("image/jpeg", Some(ImageFormat::Jpeg)),
            ("image/webp", Some(ImageFormat::WebP)),
            ("image/png; charset=utf-8", Some(ImageFormat::Png)),
            ("text/html", None),
        ] {
            let mut mime = header.to_owned();
            normalize_mime(&mut mime);
            assert_eq!(ImageFormat::from_mime_type(mime), expected);
        }
    }
}
