//! 使用随项目分发的指纹 WASM。原始音频只在本机内存中存在，网络请求仅发送指纹。
use crate::{number, online_track, provider::Provider, Result, Track};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, SampleFormat, StreamConfig,
};
use rodio::{source::UniformSourceIterator, Decoder};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use wasmi::{Caller, Engine, Error, Func, Linker, Module, Store, Val};

type Bindings = HashMap<String, (u64, i32)>;
fn invalid() -> Error {
    Error::new("指纹模块接口不匹配")
}
fn host(
    name: &str,
    mut caller: Caller<'_, Bindings>,
    args: &[Val],
    out: &mut [Val],
) -> Result<(), Error> {
    let arg = |i: usize| {
        args.get(i)
            .and_then(Val::i32)
            .map(|n| n as usize)
            .ok_or_else(invalid)
    };
    let memory = caller
        .get_export("B")
        .and_then(|e| e.into_memory())
        .ok_or_else(invalid)?;
    match name {
        "l" | "c" => {
            let i = usize::from(name == "c");
            let bytes = memory.data(&caller).get(arg(i)?..).ok_or_else(invalid)?;
            let end = bytes.iter().position(|b| *b == 0).ok_or_else(invalid)?;
            let label = std::str::from_utf8(&bytes[..end])
                .map_err(|_| invalid())?
                .to_owned();
            caller
                .data_mut()
                .insert(label, (arg(i + 4)? as u64, arg(i + 5)? as i32));
        }
        "v" => {
            for i in 0..args.len() {
                memory
                    .write(&mut caller, arg(i)?, &[0; 4])
                    .map_err(|_| invalid())?;
            }
            out[0] = Val::I32(0);
        }
        "r" => {
            let (dest, start, n) = (arg(0)?, arg(1)?, arg(2)?);
            let bytes = memory.data_mut(&mut caller);
            if start.saturating_add(n) > bytes.len() || dest.saturating_add(n) > bytes.len() {
                return Err(invalid());
            }
            bytes.copy_within(start..start + n, dest);
        }
        "o" => {
            let byte = memory.data(&caller).get(arg(1)?).ok_or_else(invalid)?;
            out[0] = Val::I32(5 + i32::from(*byte));
        }
        // 一次性实例，不持有 JS 对象；这些导入仅登记类型和引用计数。
        "u" | "A" | "w" | "z" | "y" | "b" | "p" | "j" | "k" | "e" | "x" | "a" | "n" | "m" => (),
        _ => return Err(Error::new(format!("指纹模块不支持的调用：{name}"))),
    }
    Ok(())
}

fn fingerprint(samples: &[f32]) -> Result<String, Error> {
    let encoded = include_str!("../../../public/afp.wasm.js")
        .split('"')
        .nth(1)
        .ok_or_else(invalid)?;
    let engine = Engine::default();
    let module = Module::new(&engine, STANDARD.decode(encoded).map_err(|_| invalid())?)?;
    let mut store = Store::new(&engine, Bindings::new());
    let mut linker = Linker::new(&engine);
    for import in module.imports() {
        let name = import.name().to_owned();
        linker.func_new(
            import.module(),
            import.name(),
            import.ty().func().ok_or_else(invalid)?.clone(),
            move |caller, args, out| host(&name, caller, args, out),
        )?;
    }
    let instance = linker.instantiate(&mut store, &module)?.start(&mut store)?;
    instance
        .get_typed_func::<(), ()>(&store, "C")?
        .call(&mut store, ())?;
    let memory = instance.get_memory(&store, "B").ok_or_else(invalid)?;
    let table = instance.get_table(&store, "D").ok_or_else(invalid)?;
    let length = std::mem::size_of_val(samples);
    let address = instance
        .get_typed_func::<i32, i32>(&store, "E")?
        .call(&mut store, (length + 5) as i32)?;
    let bytes = memory
        .data_mut(&mut store)
        .get_mut(address as usize..)
        .and_then(|s| s.get_mut(..length + 5))
        .ok_or_else(invalid)?;
    bytes[..4].copy_from_slice(&(length as u32).to_le_bytes());
    for (chunk, sample) in bytes[4..].as_chunks_mut::<4>().0.iter_mut().zip(samples) {
        *chunk = sample.to_le_bytes();
    }
    bytes[length + 4] = 0;
    let binding = |name: &str| -> Result<(Func, i32), Error> {
        let &(index, target) = store.data().get(name).ok_or_else(invalid)?;
        let func = table
            .get(&store, index)
            .and_then(|v| v.funcref()?.func().copied())
            .ok_or_else(invalid)?;
        Ok((func, target))
    };
    let (extract, ex) = binding("ExtractQueryFP")?;
    let (size, sz) = binding("size")?;
    let (get, g) = binding("get")?;
    let vector = extract
        .typed::<(i32, i32), i32>(&store)?
        .call(&mut store, (ex, address))?;
    let count = size
        .typed::<(i32, i32), i32>(&store)?
        .call(&mut store, (sz, vector))?;
    if !(1..=65536).contains(&count) {
        return Err(invalid());
    }
    let get = get.typed::<(i32, i32, i32), i32>(&store)?;
    let mut fp = Vec::with_capacity(count as usize);
    for i in 0..count {
        fp.push(u8::try_from(get.call(&mut store, (g, vector, i))? - 5).map_err(|_| invalid())?);
    }
    Ok(STANDARD.encode(fp))
}

const BINS: usize = 180;

pub enum Input {
    #[cfg(windows)]
    System,
    Microphone,
    File(PathBuf),
}

pub struct SongMatch {
    pub song: Track,
    pub start_ms: Option<u64>,
}

fn matches(data: &serde_json::Value) -> Vec<SongMatch> {
    ["/data/result", "/result", "/data"]
        .iter()
        .find_map(|key| data.pointer(key)?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(SongMatch {
                song: online_track(row, None)?,
                start_ms: row.get("startTime").filter(|v| !v.is_null()).map(number),
            })
        })
        .collect()
}

struct CaptureState {
    stopped: AtomicBool,
    cancelled: AtomicBool,
    recording: AtomicBool,
    elapsed_ms: AtomicU32,
    peaks: [AtomicU16; BINS],
    messages: Mutex<Vec<String>>,
}

/// 每次识别单独创建。UI 只读采样时间和峰值，不持有原始音频。
#[derive(Clone)]
pub struct Capture(Arc<CaptureState>);

impl Default for Capture {
    fn default() -> Self {
        Self(Arc::new(CaptureState {
            stopped: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            recording: AtomicBool::new(false),
            elapsed_ms: AtomicU32::new(0),
            peaks: [const { AtomicU16::new(0) }; BINS],
            messages: Mutex::default(),
        }))
    }
}

impl Capture {
    pub(crate) fn same_request(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    // 只在工作线程记录阶段信息，原始采样、指纹和响应正文均不进入日志。
    pub(crate) fn log(&self, message: impl std::fmt::Display) {
        let time = chrono::Local::now();
        self.0
            .messages
            .lock()
            .unwrap()
            .push(format!("[{}] {message}", time.format("%H:%M:%S")));
    }

    pub(crate) fn drain_logs(&self, logs: &mut std::collections::VecDeque<String>) {
        let mut messages = self.0.messages.lock().unwrap();
        if messages.is_empty() {
            return;
        }
        logs.extend(messages.drain(..));
        logs.drain(..logs.len().saturating_sub(256));
    }

    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Release);
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
        self.stop();
    }

    pub fn cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }

    fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }

    pub fn recording(&self) -> bool {
        self.0.recording.load(Ordering::Acquire) && !self.stopped()
    }

    pub fn elapsed(&self) -> f32 {
        self.0.elapsed_ms.load(Ordering::Relaxed) as f32 / 1000.
    }

    pub fn peaks(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.waveform().map(f32::abs)
    }

    pub(crate) fn waveform(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.0.peaks.iter().map(|p| {
            let packed = p.load(Ordering::Relaxed);
            let magnitude = (packed >> 1) as f32 / 255.;
            if packed & 1 == 0 {
                magnitude
            } else {
                -magnitude
            }
        })
    }

    fn observe(&self, mut start: usize, samples: &[f32], rate: usize, total: usize) {
        let end = start + samples.len();
        let mut rest = samples;
        while start < end {
            let bin = start * BINS / total;
            let next = ((bin + 1) * total).div_ceil(BINS).min(end);
            let (part, tail) = rest.split_at(next - start);
            // 低位记录极性，跨回调合并仍按幅值取峰值，不向 UI 暴露 PCM 缓冲。
            let peak =
                part.iter().copied().fold(
                    0.0_f32,
                    |peak, x| {
                        if x.abs() > peak.abs() {
                            x
                        } else {
                            peak
                        }
                    },
                );
            let magnitude = (peak.abs() * 255.).round() as u8;
            let packed = u16::from(magnitude) << 1 | u16::from(peak < 0.);
            self.0.peaks[bin].fetch_max(packed, Ordering::Relaxed);
            rest = tail;
            start = next;
        }
        self.0
            .elapsed_ms
            .store((end * 1000 / rate) as u32, Ordering::Relaxed);
    }
}

fn capture<T: cpal::SizedSample + Send + 'static>(
    device: &Device,
    config: &StreamConfig,
    seconds: u32,
    control: &Capture,
) -> Result<Vec<f32>>
where
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels);
    let rate = config.sample_rate.0;
    let total = (rate * seconds) as usize;
    // 采集期间只有音频回调访问缓冲；工作线程关闭流后才接管它。
    let buffer = Arc::new(Mutex::new(Vec::with_capacity(total)));
    let input_buffer = Arc::clone(&buffer);
    let meter = control.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let errors = tx.clone();
    let stream = device
        .build_input_stream(
            config,
            move |input: &[T], _| {
                if meter.stopped() {
                    return;
                }
                let mut pcm = input_buffer.lock().unwrap();
                let start = pcm.len();
                if start == total {
                    return;
                }
                for frame in input.chunks_exact(channels).take(total - start) {
                    let mono = frame
                        .iter()
                        .map(|s| cpal::Sample::to_sample::<f32>(*s))
                        .sum::<f32>();
                    pcm.push(mono / channels as f32);
                }
                meter.observe(start, &pcm[start..], rate as usize, total);
                if pcm.len() == total {
                    let _ = tx.try_send(Ok(()));
                }
            },
            move |e| {
                let _ = errors.try_send(Err(e.to_string()));
            },
            None,
        )
        .map_err(|e| format!("无法打开音频设备：{e}"))?;
    if control.stopped() {
        return Ok(Vec::new());
    }
    stream.play().map_err(|e| format!("无法启动录音：{e}"))?;
    control.log("音频已就绪，开始录音");
    control.0.recording.store(true, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(u64::from(seconds) + 3);
    // 设备可能没有产生任何回调，停止/离开页面不能依赖下一帧音频到来。
    let outcome = loop {
        if control.stopped() {
            break Ok(());
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(result) => break result,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                break Err("采集超时，请确认音频正在播放".into())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("音频设备已断开".into()),
        }
    };
    drop(stream);
    control.0.recording.store(false, Ordering::Release);
    outcome?;
    if control.cancelled() {
        return Ok(Vec::new());
    }
    let data = std::mem::take(&mut *buffer.lock().unwrap());
    if data.len() < rate as usize {
        return Err("录音不足一秒，请再试一次".into());
    }
    Ok(
        UniformSourceIterator::new(rodio::buffer::SamplesBuffer::new(1, rate, data), 1, 8000)
            .take((seconds * 8000) as usize)
            .collect(),
    )
}

fn record(input: Input, seconds: u32, control: &Capture) -> Result<Vec<f32>> {
    let device;
    let cfg;
    let source = match input {
        // 在 WASAPI 的输出端点打开输入流即为回环采集。绝不在系统音频失败时改用麦克风。
        #[cfg(windows)]
        Input::System => {
            control.log("正在获取系统音频");
            device = cpal::default_host()
                .default_output_device()
                .ok_or("未检测到系统播放设备")?;
            cfg = device
                .default_output_config()
                .map_err(|e| format!("获取系统音频失败：{e}"))?;
            "系统音频"
        }
        Input::Microphone => {
            control.log("正在获取麦克风音频");
            device = cpal::default_host()
                .default_input_device()
                .ok_or("未检测到麦克风")?;
            cfg = device
                .default_input_config()
                .map_err(|e| format!("无法访问麦克风，请检查系统录音权限：{e}"))?;
            "麦克风"
        }
        Input::File(path) => {
            control.log("正在读取音频文件");
            let source = Decoder::try_from(std::fs::File::open(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            return Ok(UniformSourceIterator::new(source, 1, 8000)
                .take((seconds * 8000) as usize)
                .collect());
        }
    };
    match cfg.sample_format() {
        SampleFormat::F32 => capture::<f32>(&device, &cfg.config(), seconds, control),
        SampleFormat::I16 => capture::<i16>(&device, &cfg.config(), seconds, control),
        SampleFormat::U16 => capture::<u16>(&device, &cfg.config(), seconds, control),
        SampleFormat::I32 => capture::<i32>(&device, &cfg.config(), seconds, control),
        _ => Err("不支持的采样格式".into()),
    }
    .map_err(|e| format!("获取{source}失败：{e}"))
}

pub async fn recognize(
    provider: Provider,
    cookie: String,
    input: Input,
    seconds: u32,
    control: Capture,
) -> Result<Vec<SongMatch>> {
    if !(1..=15).contains(&seconds) {
        return Err("识别时长必须在 1 至 15 秒之间".into());
    }
    let worker = control.clone();
    let query = tokio::task::spawn_blocking(move || {
        if worker.cancelled() {
            return Ok(None);
        }
        let mut samples = record(input, seconds, &worker)?;
        if worker.cancelled() {
            return Ok(None);
        }
        if samples.len() < 8000 {
            return Err("录音不足一秒".to_string());
        }
        let n = ((samples.len() + 4000) / 8000).min(seconds as usize);
        samples.truncate(n * 8000);
        worker.log(format_args!(
            "录音数据已接收，时长: {n}s, 样本: {}",
            samples.len()
        ));
        if !samples.iter().any(|x| x.abs() > 0.001) {
            return Err("录音数据全为静音，请检查音频源后重试".to_string());
        }
        worker.log("正在生成音频指纹...");
        let fp = fingerprint(&samples).map_err(|e| format!("指纹生成失败：{e}"))?;
        worker.log(format_args!("指纹长度: {} 字符", fp.len()));
        Ok(Some((n, fp)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some((duration, fp)) = query.filter(|_| !control.cancelled()) else {
        return Ok(Vec::new());
    };
    control.log("正在请求 API...");
    let result = provider
        .call(
            "/audio/match",
            serde_json::json!({"duration":duration,"audioFP":fp}),
            &cookie,
        )
        .await
        .map_err(|e| format!("识别请求失败：{e}"))?;
    Ok(matches(&result))
}

#[cfg(test)]
mod tests {
    #[test]
    fn skips_invalid_matches_without_shifting_song_offsets() {
        let rows = serde_json::json!([
            {"song": {"id": 1, "name": "第一首"}, "startTime": 0},
            {"song": {}, "startTime": 50},
            {"song": {"id": 3, "name": "第三首"}, "startTime": 12345},
            {"song": {"id": 4, "name": "第四首"}}
        ]);
        for data in [
            serde_json::json!({"data":{"result":rows}}),
            serde_json::json!({"result":rows}),
            serde_json::json!({"data":rows}),
        ] {
            let matches = super::matches(&data);
            let timed: Vec<_> = matches
                .iter()
                .map(|item| (item.song.id.as_str(), item.start_ms))
                .collect();
            assert_eq!(timed, [("1", Some(0)), ("3", Some(12345)), ("4", None)]);
        }
    }

    #[test]
    fn peak_meter_preserves_transients_across_uneven_buffers() {
        let meter = super::Capture::default();
        let mut samples = [0_f32; 8000];
        samples[1] = -1.;
        samples[44] = 0.25;
        samples[45] = -0.5;
        samples[7999] = 0.75;
        for (i, part) in samples.chunks(17).enumerate() {
            meter.observe(i * 17, part, 8000, samples.len());
        }
        let mut waveform = meter.waveform();
        assert_eq!(waveform.next(), Some(-1.));
        assert!(waveform.next().unwrap() < 0.);
        let mut peaks = meter.peaks();
        assert_eq!(peaks.next(), Some(1.));
        assert!((peaks.next().unwrap() - 0.5).abs() < 0.004);
        assert!((peaks.last().unwrap() - 0.75).abs() < 0.004);
        assert_eq!(meter.elapsed(), 1.);
    }

    #[test]
    fn matches_original_fingerprint_for_one_second() {
        let signal: Vec<_> = (0..8000u32)
            .map(|i| (((i * i).wrapping_mul(3571) >> 12 & 65535) as f32 - 32768.) / 65536.)
            .collect();
        assert_eq!(
            super::fingerprint(&signal).unwrap(),
            concat!(
                "uLsYcabnjbmgFsxqyv/mkbYggV2k3XtNuzCCu3c1SM2zhcF4pcGZRFQbFd3gbIgy",
                "2huTkVaUS7YKeEo915tQTIVAXJfKtxK1rZwpYOHEsKwcQNgAohLZPhLnq/OFF40B",
                "jlp9FH9RhDPNf0HzFDs0IkbVpzWIv39a4g2J4PGDai2Cqd3zACmyQ5mgHzYT6k1X"
            )
        );
    }
}
