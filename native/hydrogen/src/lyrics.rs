//! 普通 LRC、增强 LRC、网易云混合歌词及逐字歌词，统一为按毫秒排序的行。

#[derive(Clone, Debug)]
struct Word {
    ms: u64,
    duration: u64,
    end: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub ms: u64,
    pub text: String,
    pub translation: String,
    pub romanization: String,
    words: Vec<Word>,
    estimated_ms: f32,
}

impl Line {
    pub(crate) fn has_words(&self) -> bool {
        !self.words.is_empty()
    }

    // 使用绝对播放时间，暂停和回拖都不依赖动画历史；词间停顿时保留前一个词的填充。
    pub fn progress(&self, position_ms: u64, next_ms: u64) -> f32 {
        if position_ms < self.ms {
            return 0.;
        }
        if !self.has_words() {
            let available = next_ms.saturating_sub(self.ms).max(600) as f32;
            let typical = self.estimated_ms.max(1200.);
            let cap = if available > typical * 2.5 {
                typical * 1.4
            } else {
                available * 0.95
            };
            let sung = typical.max(available * 0.75).min(cap).max(1200.);
            return ((position_ms - self.ms) as f32 / sung).min(1.);
        }
        let n = self.words.partition_point(|w| w.ms <= position_ms);
        if n == 0 {
            return 0.;
        }
        let word = &self.words[n - 1];
        let start = if n > 1 { self.words[n - 2].end } else { 0. };
        let until = self.words.get(n).map_or(next_ms, |w| w.ms);
        let duration = if word.duration == 0 {
            until.saturating_sub(word.ms).max(1)
        } else {
            word.duration
        };
        start + (word.end - start) * ((position_ms - word.ms) as f32 / duration as f32).min(1.)
    }
}

pub(crate) fn from_response(data: &serde_json::Value) -> Vec<Line> {
    use crate::text;
    let yrc = text(data, &["/yrc/lyric"]);
    if !yrc.is_empty() {
        let lines = parse(
            yrc,
            text(data, &["/ytlrc/lyric", "/tlyric/lyric"]),
            text(data, &["/yromalrc/lyric", "/romalrc/lyric"]),
        );
        if lines.iter().any(Line::has_words) || text(data, &["/lrc/lyric"]).is_empty() {
            return lines;
        }
    }
    parse(
        text(data, &["/lrc/lyric"]),
        text(data, &["/tlyric/lyric", "/ytlrc/lyric"]),
        text(data, &["/romalrc/lyric", "/yromalrc/lyric"]),
    )
}

pub(crate) fn from_local(raw: &str) -> Vec<Line> {
    // 单个 JSON 对象可能包含三轨，也可能只是逐行附加信息。
    if raw.trim_start().starts_with('{') {
        if let Ok(data) = serde_json::from_str::<serde_json::Value>(raw) {
            if data.get("lrc").is_some() || data.get("yrc").is_some() {
                return from_response(&data);
            }
        }
    }
    parse(raw, "", "")
}

pub fn active(lines: &[Line], ms: u64) -> Option<usize> {
    lines.partition_point(|line| line.ms <= ms).checked_sub(1)
}

pub fn parse(lrc: &str, translated: &str, romanized: &str) -> Vec<Line> {
    let (mut lines, offset) = rows(lrc, 0);
    if !lines.is_empty() {
        align(&mut lines, translated, offset, |line| &mut line.translation);
        align(&mut lines, romanized, offset, |line| &mut line.romanization);
        estimate_duration(&mut lines);
    }
    lines
}

// 普通 LRC 无词级时间，用整首歌每毫秒字数的中位数估算，避免长间奏拉慢每一句。
fn estimate_duration(lines: &mut [Line]) {
    if lines.iter().all(Line::has_words) {
        return;
    }
    let count = |line: &Line| line.text.chars().filter(|c| !c.is_whitespace()).count();
    let mut rates = Vec::new();
    for pair in lines.windows(2) {
        let span = pair[1].ms - pair[0].ms;
        let units = count(&pair[0]);
        if span > 500 && units >= 2 {
            rates.push(units as f32 / span as f32);
        }
    }
    let mid = rates.len() / 2;
    let rate = (!rates.is_empty()).then(|| *rates.select_nth_unstable_by(mid, f32::total_cmp).1);
    for line in lines.iter_mut().filter(|line| !line.has_words()) {
        let units = count(line) as f32;
        line.estimated_ms = rate.map_or(units * 320. + 300., |r| units / r);
    }
}

fn align(lines: &mut [Line], raw: &str, offset: i64, field: fn(&mut Line) -> &mut String) {
    if raw.is_empty() {
        return;
    }
    // 同一时间戳可出现多次，按出现顺序逐一配对，不让缺失的译文影响下一行。
    let mut extras = rows(raw, offset).0;
    let mut cursor = 0;
    for extra in &mut extras {
        while cursor < lines.len() && lines[cursor].ms < extra.ms {
            cursor += 1;
        }
        if cursor < lines.len() && lines[cursor].ms == extra.ms {
            *field(&mut lines[cursor]) = std::mem::take(&mut extra.text);
            cursor += 1;
        }
    }
    // 心动和逐字接口的副轨有少量偏移，精确配对完成后才给未匹配行找最近的半秒内副轨。
    for extra in extras.into_iter().filter(|line| !line.text.is_empty()) {
        let after = lines.partition_point(|line| line.ms < extra.ms);
        let closest = [after.checked_sub(1), (after < lines.len()).then_some(after)]
            .into_iter()
            .flatten()
            .min_by_key(|&index| lines[index].ms.abs_diff(extra.ms));
        if let Some(index) = closest {
            let target = &mut lines[index];
            if target.ms.abs_diff(extra.ms) < 500 && field(target).is_empty() {
                *field(target) = extra.text;
            }
        }
    }
}

fn number(raw: &str) -> Option<u64> {
    raw.as_bytes()
        .first()?
        .is_ascii_digit()
        .then(|| raw.parse().ok())?
}

fn timestamp(raw: &str) -> Option<u64> {
    if let Some((start, duration)) = raw.split_once(',') {
        number(duration)?;
        return number(start);
    }
    let (minutes, rest) = raw.split_once(':')?;
    let (seconds, fraction) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    let seconds = number(seconds)?;
    if seconds >= 60 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms = fraction
        .bytes()
        .chain(*b"000")
        .take(3)
        .fold(0, |n, digit| n * 10 + u64::from(digit - b'0'));
    number(minutes)?
        .checked_mul(60_000)?
        .checked_add(seconds * 1000 + ms)
}

fn word_marker(marker: &str, relative: bool, line_ms: u64) -> Option<(u64, u64)> {
    if marker.contains(':') {
        return Some((timestamp(marker)?, 0));
    }
    let mut fields = marker.split(',');
    let ms = number(fields.next()?)?;
    let duration = number(fields.next()?)?;
    number(fields.next()?)?;
    if fields.next().is_some() {
        return None;
    }
    Some((
        if relative {
            ms.checked_add(line_ms)?
        } else {
            ms
        },
        duration,
    ))
}

fn line_text(text: &str, ms: u64) -> Line {
    // 逐字进度和排版必须使用相同的字符数，否则组合附标会额外占用一拍。
    let text = crate::nfc(text);
    // YRC 圆括号是绝对时间，KRC 尖括号是相对于行首的毫秒；普通和声括号不能删除。
    let mut line = Line {
        ms,
        ..Default::default()
    };
    let mut units = 0;
    let mut append = |line: &mut Line, part: &str| {
        line.text.push_str(part);
        units += part.chars().filter(|c| !c.is_whitespace()).count();
        if let Some(last) = line.words.last_mut() {
            last.end = units as f32;
        }
    };
    let mut start = 0;
    let mut open = None;
    for (pos, ch) in text.char_indices() {
        match ch {
            '(' | '<' => open = Some((pos, if ch == '(' { ')' } else { '>' })),
            ')' | '>' => {
                let Some((left, end)) = open.take() else {
                    continue;
                };
                if ch != end {
                    continue;
                }
                let Some((at, duration)) = word_marker(&text[left + 1..pos], end == '>', ms) else {
                    continue;
                };
                append(&mut line, &text[start..left]);
                line.words.push(Word {
                    ms: at,
                    duration,
                    end: 0.,
                });
                start = pos + 1;
            }
            _ => (),
        }
    }
    append(&mut line, &text[start..]);
    line.text.truncate(line.text.trim_end().len());
    if !line.words.is_empty() {
        if units == 0 || line.words.windows(2).any(|w| w[0].ms > w[1].ms) {
            line.words.clear();
        } else {
            for word in &mut line.words {
                word.end /= units as f32;
            }
        }
    }
    let leading = line.text.len() - line.text.trim_start().len();
    line.text.drain(..leading);
    line
}

fn rich_text(row: &str) -> Option<Line> {
    let data: serde_json::Value = serde_json::from_str(row).ok()?;
    let ms = data["t"].as_u64().or_else(|| number(data["t"].as_str()?))?;
    let text: String = data["c"]
        .as_array()?
        .iter()
        .filter_map(|part| part["tx"].as_str())
        .collect();
    (!text.trim().is_empty()).then(|| Line {
        ms,
        text: crate::nfc(text).into_owned(),
        ..Default::default()
    })
}

fn rows(raw: &str, mut offset: i64) -> (Vec<Line>, i64) {
    let mut result = Vec::new();
    let mut stamps = Vec::new();
    let mut plain = String::new();
    // 避免单行大量重复时间标签将一段文本展开成过大的播放列表。
    let mut remaining = 8 * 1024 * 1024usize;
    for row in raw
        .trim_start_matches('\u{feff}')
        .split(['\n', '\r'])
        .map(str::trim)
    {
        if row.is_empty() {
            continue;
        }
        if row.starts_with('{') {
            if let Some(entry) = rich_text(row) {
                result.push(entry);
            }
            continue;
        }
        if !row.starts_with('[') {
            if result.is_empty() {
                if !plain.is_empty() {
                    plain.push('\n');
                }
                plain.push_str(row);
            }
            continue;
        }
        stamps.clear();
        let mut text = row;
        while let Some((tag, rest)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if let Some(ms) = timestamp(tag) {
                stamps.push(ms);
            } else if let Some((_, value)) = tag
                .split_once(':')
                .filter(|(key, _)| key.eq_ignore_ascii_case("offset"))
            {
                if let Ok(value) = value.trim().parse() {
                    offset = value;
                }
            } else {
                break;
            }
            text = rest.trim_start();
        }
        if stamps.is_empty() || text.is_empty() {
            continue;
        }
        let line = line_text(text, stamps[0]);
        if line.text.is_empty() {
            continue;
        }
        let cost = (line.text.len()
            + std::mem::size_of::<Line>()
            + std::mem::size_of_val(line.words.as_slice()))
        .saturating_mul(stamps.len());
        if cost > remaining {
            break;
        }
        remaining -= cost;
        for &ms in &stamps[1..] {
            let mut duplicate = line.clone();
            for word in &mut duplicate.words {
                word.ms = ms.saturating_add(word.ms.saturating_sub(line.ms));
            }
            duplicate.ms = ms;
            result.push(duplicate);
        }
        result.push(line);
    }
    if result.is_empty() && !plain.is_empty() {
        result.push(Line {
            text: crate::nfc(plain).into_owned(),
            ..Default::default()
        });
    } else {
        result.sort_by_key(|line| line.ms);
        // LRC 的正 offset 代表提前显示。文件末尾的 offset 也作用于整首歌。
        if offset != 0 {
            let delta = offset.saturating_neg();
            for line in &mut result {
                line.ms = line.ms.saturating_add_signed(delta);
                for word in &mut line.words {
                    word.ms = word.ms.saturating_add_signed(delta);
                }
            }
        }
    }
    (result, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_align_repeated_and_out_of_order_timestamps() {
        let lines = parse(
            "\u{feff}[ar:作者]\r\n[01:02.50][00:01.5]chorus\r[00:03]solo\n[offset:+200]",
            "[00:03.000]独唱\n[00:01.500][01:02.5]合唱",
            "[offset:-100]\n[00:02.70]du chang",
        );
        assert_eq!(
            lines.iter().map(|l| l.ms).collect::<Vec<_>>(),
            [1300, 2800, 62300]
        );
        assert_eq!(lines[0].translation, "合唱");
        assert_eq!(lines[1].translation, "独唱");
        assert_eq!(lines[1].romanization, "du chang");
        assert_eq!(lines[2].text, "chorus");
        assert_eq!(lines[2].translation, "合唱");
        assert!(lines[2].romanization.is_empty());
    }

    #[test]
    fn should_preserve_word_spacing_and_credits_in_mixed_netease_lyrics() {
        let lines = parse(
            "{\"t\":0,\"c\":[{\"tx\":\"作词：\"},{\"tx\":\"甲\"}]}\n[1450,600](1450,200,0)Hello (1650,400,0)world (echo)\n[00:03.001]<00:03.01>一<00:03.1>二",
            "[00:01.45]你好", "[1450,600](1450,600,0)hello",
        );
        assert_eq!(lines[0].text, "作词：甲");
        assert_eq!(lines[1].text, "Hello world (echo)");
        assert_eq!(lines[1].translation, "你好");
        assert_eq!(lines[1].romanization, "hello");
        assert_eq!(lines[2].text, "一二");
    }

    #[test]
    fn decomposed_lyrics_keep_word_timing_and_compose_all_tracks() {
        let lines = parse(
            "[1000,1000](1000,500,0)и\u{306}(1500,500,0)ё",
            "[00:01]か\u{3099}・한",
            "[00:01]Cafe\u{301}",
        );
        assert_eq!(lines[0].text, "йё");
        assert_eq!(lines[0].progress(1500, 2000), 0.5);
        assert_eq!(lines[0].translation, "が・한");
        assert_eq!(lines[0].romanization, "Café");
        assert_eq!(from_local("И\u{306} ①")[0].text, "Й ①");
        let credit = r#"{"t":0,"c":[{"tx":"е"},{"tx":"\u0308"}]}"#;
        assert_eq!(from_local(credit)[0].text, "ё");
    }

    #[test]
    fn word_fill_respects_pauses_offsets_and_backward_seeks() {
        for raw in [
            "[1000,1800](1000,200,0)开(2000,800,0)始",
            "[1000,1800]<0,200,0>开<1000,800,0>始",
        ] {
            let lines = from_local(&format!("{raw}\n[offset:100]"));
            let line = &lines[0];
            assert_eq!(line.text, "开始");
            assert_eq!(line.progress(2300, 3000), 0.75);
            assert_eq!(line.progress(1500, 3000), 0.5);
            assert_eq!(line.progress(1000, 3000), 0.25);
            assert_eq!(line.progress(300, 3000), 0.0);
            assert_eq!(line.progress(2800, 3000), 1.0);
        }
        let raw = r#"{"lrc":{"lyric":"[00:01]晨光"},"tlyric":{"lyric":"[00:01]Dawn"},"romalrc":{"lyric":"[00:01]chen guang"}}"#;
        let lines = from_local(raw);
        assert_eq!(lines[0].translation, "Dawn");
        assert_eq!(lines[0].romanization, "chen guang");
        assert_eq!(lines[0].progress(4800, 30000), 1.);
    }

    #[test]
    fn should_seek_backwards_and_handle_equal_or_missing_stamps() {
        let lines = parse(
            "[00:09]last\n[00:01]a\n[00:01.0]b\n[00:03]",
            "[00:01]甲\n[00:01]乙",
            "",
        );
        assert_eq!(active(&lines, 10000), Some(2));
        assert_eq!(active(&lines, 1000), Some(1));
        assert_eq!(lines[1].translation, "乙");
        assert_eq!(active(&lines, 999), None);
        assert_eq!(active(&[], u64::MAX), None);
    }

    #[test]
    fn mixed_tracks_keep_exact_matches_before_approximating_offsets() {
        let lines = parse(
            "[00:01]甲\n[00:02]乙\n[00:03]丙",
            "[00:00.82]a\n[00:01.86]错配\n[00:02]b\n[00:03.5]c",
            "",
        );
        assert_eq!(lines[0].translation, "a");
        assert_eq!(lines[1].translation, "b");
        assert!(lines[2].translation.is_empty());
    }

    #[test]
    fn ordinary_lines_keep_the_song_tempo_across_a_long_break() {
        let lines = parse("[00:00]慢歌\n[00:04]两字\n[00:08]尾声\n[00:30]结束", "", "");
        assert!((lines[2].progress(10_800, 30_000) - 0.5).abs() < 0.001);
        assert_eq!(lines[2].progress(14_000, 30_000), 1.);
    }

    #[test]
    fn should_clamp_early_lyrics_and_skip_invalid_timing() {
        let lines = parse(
            "[offset:500]\n[00:00.030]开头\n[00:61]bad\n[18446744073709551615:02]bad\n{garbage}",
            "",
            "",
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].ms, 0);
        assert_eq!(lines[0].text, "开头");
        assert_eq!(parse("一\r\n二", "", "")[0].text, "一\n二");
    }
}
