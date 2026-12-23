use std::{collections::VecDeque, time::Instant};

pub const SERVICE: u128 = 0x7905f431_b5ce_4e99_a40f_4b1e122d00d0;
pub const NS: u128 = 0x9fbf120d_6301_42d9_8c58_25e699a21dbd;
pub const DS: u128 = 0x22eac6e9_24d6_4bb5_be44_b36ace7c7bfb;
pub const CP: u128 = 0x69d1d8f3_45e1_49a8_9821_9bbdfdaad9d9;

#[derive(Debug, PartialEq, Clone)]
pub struct Preview {
    pub uid: u32,
    pub app: String,
    pub title: String,
    pub body: String,
}

const TITLE_BYTES: u16 = 192;
const BODY_BYTES: u16 = 1024;
const ATTRIBUTES: [(u8, usize); 3] = [
    (0, 512),
    (1, TITLE_BYTES as usize),
    (3, BODY_BYTES as usize),
];

pub fn request(uid: u32) -> [u8; 12] {
    let [a, b, c, d] = uid.to_le_bytes();
    let [tl, th] = TITLE_BYTES.to_le_bytes();
    let [bl, bh] = BODY_BYTES.to_le_bytes();
    [0, a, b, c, d, 0, 1, tl, th, 3, bl, bh]
}

// DS fragments have no sequence numbers or per-fragment UID. Only one command
// may be in flight. A lost fragment or timeout invalidates this entire stream.
#[derive(Default)]
pub struct Engine {
    queue: VecDeque<Event>,
    current: Option<Event>,
    bytes: Vec<u8>,
    suppressed: std::collections::HashSet<u32>,
}

#[derive(Clone, Copy)]
pub struct Event {
    pub uid: u32,
    pub received: Instant,
    pub silent: bool,
    cancelled: bool,
}

impl Engine {
    pub fn event(&mut self, packet: &[u8], received: Instant) -> Result<Option<u32>, &'static str> {
        if packet.len() != 8 || packet[0] > 2 {
            return Err("NS 数据无效");
        }
        let uid = u32::from_le_bytes(packet[4..].try_into().unwrap());
        self.queue.retain(|e| e.uid != uid);
        if let Some(e) = self.current.as_mut().filter(|e| e.uid == uid) {
            e.cancelled = true;
        }
        if packet[0] == 2 {
            self.suppressed.remove(&uid);
            return Ok(Some(uid));
        }
        if packet[1] & 4 != 0 {
            if self.suppressed.len() >= 4096 {
                return Err("历史通知过多");
            }
            self.suppressed.insert(uid);
            return Ok(None);
        }
        if packet[0] == 0 {
            self.suppressed.remove(&uid);
        }
        if self.suppressed.contains(&uid) {
            return Ok(None);
        }
        if self.queue.len() >= 128 {
            return Err("通知队列已满");
        }
        let e = Event {
            uid,
            received,
            silent: packet[1] & 1 != 0,
            cancelled: false,
        };
        if packet[2] == 1 {
            self.queue.push_front(e);
        } else {
            self.queue.push_back(e);
        }
        Ok(None)
    }
    pub fn start(&mut self) -> Option<Event> {
        if self.current.is_some() {
            return None;
        }
        self.bytes.clear();
        self.current = self.queue.pop_front();
        self.current
    }
    pub fn abort(&mut self) {
        self.current = None;
        self.bytes.clear();
    }
    pub fn push(
        &mut self,
        packet: &[u8],
    ) -> Result<Option<(Event, Option<Preview>)>, &'static str> {
        let Some(event) = self.current else {
            return Ok(None);
        };
        let max_response = 5 + ATTRIBUTES.iter().map(|(_, limit)| 3 + limit).sum::<usize>();
        if self.bytes.len() + packet.len() > max_response {
            return Err("DS 响应过长");
        }
        self.bytes.extend_from_slice(packet);
        let b = &self.bytes;
        if b.len() < 5 {
            return Ok(None);
        }
        if b[0] != 0 || b[1..5] != event.uid.to_le_bytes() {
            return Err("DS 命令或 UID 不匹配");
        }
        let mut pos = 5;
        let mut fields = [&[][..]; 3];
        for (i, (id, limit)) in ATTRIBUTES.into_iter().enumerate() {
            if b.len() < pos + 3 {
                return Ok(None);
            }
            if b[pos] != id {
                return Err("DS 属性顺序错误");
            }
            let size = u16::from_le_bytes([b[pos + 1], b[pos + 2]]) as usize;
            if size > limit {
                return Err("DS 属性超出请求长度");
            }
            pos += 3;
            if b.len() < pos + size {
                return Ok(None);
            }
            fields[i] = &b[pos..pos + size];
            pos += size;
        }
        if pos != b.len() {
            return Err("DS 多余数据");
        }
        let [app, title, body] = fields.map(|v| {
            String::from_utf8_lossy(v)
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect()
        });
        let data = (!event.cancelled).then_some(Preview {
            uid: event.uid,
            app,
            title,
            body,
        });
        self.abort();
        Ok(Some((event, data)))
    }
}

pub fn demo_response(uid: u32) -> Vec<u8> {
    let mut data = request(uid)[..5].to_vec();
    for (id, value) in [
        (0, "PulseBridge"),
        (1, "通知显示测试"),
        (3, "你好，Windows！这条示例来自本地回放。"),
    ] {
        data.push(id);
        data.extend((value.len() as u16).to_le_bytes());
        data.extend(value.as_bytes());
    }
    data
}

pub fn replay(uid: u32, chunk: usize) -> Result<Preview, &'static str> {
    let mut engine = Engine::default();
    let mut ns = [0, 0, 6, 1, 0, 0, 0, 0];
    ns[4..].copy_from_slice(&uid.to_le_bytes());
    engine.event(&ns, Instant::now())?;
    engine.start();
    for part in demo_response(uid).chunks(chunk.max(1)) {
        if let Some((_, Some(p))) = engine.push(part)? {
            return Ok(p);
        }
    }
    Err("回放未完成")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ns(e: &mut Engine, id: u8, flags: u8, uid: u8) {
        e.event(&[id, flags, 0, 0, uid, 0, 0, 0], Instant::now())
            .unwrap();
    }
    #[test]
    fn wire_format() {
        assert_eq!(
            request(0x12345678),
            [0, 120, 86, 52, 18, 0, 1, 192, 0, 3, 0, 4]
        );
    }
    #[test]
    fn long_utf8_notification_in_fragments() {
        let mut e = Engine::default();
        ns(&mut e, 0, 0, 0);
        e.start();
        let title = "题".repeat(64);
        let body = format!("{}!", "文".repeat(341));
        let mut data = vec![0; 5];
        for (id, value) in [(0, "app"), (1, title.as_str()), (3, body.as_str())] {
            data.push(id);
            data.extend((value.len() as u16).to_le_bytes());
            data.extend(value.as_bytes());
        }
        let mut result = None;
        for part in data.chunks(17) {
            result = e.push(part).unwrap();
        }
        let p = result.unwrap().1.unwrap();
        assert_eq!(p.title, title);
        assert_eq!(p.body, body);
        ns(&mut e, 0, 0, 0);
        e.start();
        let end = data.len() - body.len();
        data[end - 2..end].copy_from_slice(&1025u16.to_le_bytes());
        assert!(e.push(&data[..end]).is_err());
    }
    #[test]
    fn all_fragment_sizes() {
        for n in 1..=120 {
            let p = replay(u32::MAX, n).unwrap();
            assert_eq!(p.title, "通知显示测试");
            assert!(p.body.ends_with("回放。"));
        }
    }
    #[test]
    fn removed_mid_stream() {
        let mut e = Engine::default();
        ns(&mut e, 0, 0, 2);
        e.start();
        let d = demo_response(2);
        e.push(&d[..14]).unwrap();
        ns(&mut e, 2, 0, 2);
        ns(&mut e, 0, 0, 3);
        assert!(e.start().is_none());
        assert!(e.push(&d[14..]).unwrap().unwrap().1.is_none());
        assert_eq!(e.start().unwrap().uid, 3);
    }
    #[test]
    fn history_and_modification() {
        let mut e = Engine::default();
        ns(&mut e, 0, 4, 1);
        ns(&mut e, 1, 0, 1);
        assert!(e.start().is_none());
        ns(&mut e, 0, 0, 2);
        ns(&mut e, 1, 1, 2);
        assert!(e.start().unwrap().silent);
        e.abort();
        assert!(e.start().is_none());
    }
    #[test]
    fn wrong_uid() {
        let mut e = Engine::default();
        ns(&mut e, 0, 0, 1);
        e.start();
        assert!(e.push(&demo_response(2)).is_err());
    }
    #[test]
    fn invalid_lengths() {
        let mut e = Engine::default();
        assert!(e.event(&[0; 7], Instant::now()).is_err());
        ns(&mut e, 0, 0, 0);
        e.start();
        assert!(e.push(&[0, 0, 0, 0, 0, 0, 255, 255]).is_err());
    }
    #[test]
    fn empty_and_emoji() {
        let mut e = Engine::default();
        ns(&mut e, 0, 0, 0);
        e.start();
        let mut b = vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 3, 4, 0];
        b.extend("😄".as_bytes());
        let p = e.push(&b).unwrap().unwrap().1.unwrap();
        assert_eq!(p.body, "😄");
        assert!(p.title.is_empty());
    }
    #[test]
    fn bounded_burst() {
        let mut e = Engine::default();
        for i in 0..128 {
            ns(&mut e, 0, 0, i);
        }
        assert!(e
            .event(&[0, 0, 0, 0, 200, 0, 0, 0], Instant::now())
            .is_err());
    }
}
