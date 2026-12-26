use super::*;
impl Sheet<'_> {
    unsafe fn card(&self, [x, y, w, h]: Box4, title: &str, items: &[(&str, String)]) {
        self.panel([x, y, w, h], self.soft);
        self.text([x + 15, y + 5, w - 30, 34], title, 16, self.ink, true);
        let step = (h - 44) / items.len().max(1) as i32;
        for (i, (name, value)) in items.iter().enumerate() {
            let top = y + 39 + i as i32 * step;
            let split = (w / 2).max(104);
            self.text([x + 15, top, split - 15, step], name, 14, self.muted, false);
            self.right([x + split, top, w - split - 14, step], value, self.ink);
            if i > 0 {
                self.g.line(
                    &[
                        ((x + 15) as f32, top as f32),
                        ((x + w - 15) as f32, top as f32),
                    ],
                    1.,
                    self.base,
                );
            }
        }
    }
    unsafe fn totals(&self, y: i32) {
        let s = &self.app.monitor.stats;
        let (x, w) = (self.x, self.w);
        let n = s.count();
        let popup = s.outcomes[0];
        self.panel([x, y, w, 114], self.soft);
        for (i, (name, num, c)) in [
            ("本次接收", n, self.ink),
            ("触发弹窗", popup, self.accent),
            ("未触发", n - popup, self.warn),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = x + 16 + i as i32 * w / 3;
            self.text([bx, y + 8, 64, 40], name, 14, c, false);
            self.text(
                [bx + 65, y + 8, w / 3 - 84, 40],
                &format!("{num} 条"),
                if num > 99999 { 16 } else { 21 },
                c,
                true,
            );
        }
        let width = (w - 32) as f32;
        let split = if n == 0 {
            0.
        } else {
            width * popup as f32 / n as f32
        };
        for (offset, len, c) in [
            (0., split, self.accent),
            (
                split,
                width - split,
                if n == 0 { self.base } else { self.warn },
            ),
        ] {
            if len > 0. {
                self.g.panel(
                    [(x + 16) as f32 + offset, (y + 54) as f32, len, 12.],
                    2.0_f32.min(len / 2.),
                    c,
                    1.,
                );
            }
        }
        self.text(
            [x + 16, y + 73, w - 32, 31],
            "全屏、锁屏等情况下，通知可能不会弹出。",
            13,
            self.muted,
            false,
        );
    }
    unsafe fn connection(&self) {
        let (x, w) = (self.x, self.w);
        let n = self.app.monitor.stats.count();
        let connected = matches!(self.app.status, Status::Linked | Status::Connected);
        let ready = self.app.status == Status::Connected && !self.app.monitor.stats.stopped;
        self.panel([x, 69, w, 49], self.soft);
        let count = format!("已接收 {n} 条");
        for (i, (ok, name)) in [
            (
                connected,
                if connected {
                    "蓝牙已连接"
                } else {
                    "蓝牙未接通"
                },
            ),
            (ready, window::state(self.app)),
            (n > 0, &count),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = x + 20 + i as i32 * w / 3;
            let c = if ok { self.good } else { self.muted };
            self.g.dot(bx as f32, 93., 4., c, 1.);
            self.text([bx + 13, 69, w / 3 - 36, 49], name, 14, c, true);
        }
    }
    pub(super) unsafe fn metrics(&mut self, page: usize) {
        let m = &self.app.monitor;
        let ui = &m.window;
        let s = &m.stats;
        let t = now();
        let elapsed = m.started.elapsed().as_secs();
        let (x, w, h) = (self.x, self.w, self.h);
        let n = s.count();
        let avg = |v: f64| ms((n > 0).then(|| v / n as f64));
        let u = s.trend.back();
        let mib = |v: f64| format!("{v:.1} MiB");
        let private = u.map_or_else(|| "—".into(), |v| mib(v.private_mb));
        match page {
            0 => {
                self.connection();
                self.title(127, "通知处理");
                self.button([x + w - 96, 125, 96, 32], "查看详情", Page(2));
                self.totals(165);
                let checks = m.checks();
                let facts = [
                    if s.denied > 0 {
                        format!("连续拒绝 {} 次", s.denied)
                    } else if let Some(start) = s.linked {
                        format!("已等待 {} 秒", start.elapsed().as_secs())
                    } else if s.slow > 0 {
                        format!("就绪较慢 {} 次", s.slow)
                    } else {
                        format!("就绪 {} 次", s.ready)
                    },
                    if s.protocol + s.timeouts > 0 {
                        format!("协议异常或超时 {} 次", s.protocol + s.timeouts)
                    } else if checks[1].1 >= Level::Watch {
                        format!("P95 {}", ms(s.p95()))
                    } else {
                        format!("平均解析 {}", avg(s.sum))
                    },
                    if s.missed > 0 {
                        format!("采样失败 {} 次", s.missed)
                    } else if s.growing {
                        "资源持续增长".into()
                    } else {
                        format!("私有内存 {private}")
                    },
                    if checks[3].1 >= Level::Watch {
                        checks[3].2.clone()
                    } else {
                        format!("已监控 {} 分钟", elapsed / 60)
                    },
                ];
                self.panel([x, 292, w, 32], self.soft);
                for (dx, name) in [(16, "监控项"), (w / 3, "关键指标"), (w - 99, "本次状态")]
                {
                    self.text([x + dx, 292, 90, 32], name, 13, self.muted, false);
                }
                let row = ((h - 369) / 4).clamp(36, 65);
                for (i, Check(name, level, _, _)) in checks.iter().enumerate() {
                    let y = 325 + i as i32 * row;
                    self.text([x + 16, y, w / 3 - 20, row], name, 14, self.ink, true);
                    self.text(
                        [x + w / 3, y, w - w / 3 - 112, row],
                        &facts[i],
                        14,
                        self.ink,
                        false,
                    );
                    self.text(
                        [x + w - 99, y, 90, row],
                        level.label(),
                        14,
                        match level {
                            Level::Unknown => self.muted,
                            Level::Normal => self.good,
                            _ => self.warn,
                        },
                        true,
                    );
                    self.hit([x, y, w, row], Page(i + 1));
                }
            }
            1 => {
                self.connection();
                let bw = (w - 16) / 2;
                let mut times = vec![
                    ("监控开始至就绪", ms(s.startup.map(|v| v as f64))),
                    ("蓝牙接通至就绪", ms(s.last_wait.map(|v| v as f64))),
                ];
                if let Some(start) = s.linked {
                    times.push(("当前等待", format!("{} 秒", start.elapsed().as_secs())));
                }
                let mut recovery = vec![("通知就绪", format!("{} 次", s.ready))];
                for (label, count) in [
                    ("连接中断", s.lost),
                    ("连接重试", s.retries),
                    ("会话重建", s.rebuilt),
                    ("连续拒绝", s.denied),
                ] {
                    if count > 0 {
                        recovery.push((label, format!("{count} 次")));
                    }
                }
                let height = if recovery.len() > 3 { 191 } else { 155 };
                self.card([x, 134, bw, height], "连接耗时", &times);
                self.card([x + w - bw, 134, bw, height], "连接恢复", &recovery);
                let y = height + 149;
                self.title(y, "最近事件");
                self.button([x + w - 96, y, 96, 32], "全部记录", Page(4));
                let rows: Vec<_> = m
                    .store
                    .events
                    .iter()
                    .rev()
                    .take(2)
                    .map(|e| (e.kind.label(), age(t, e.at)))
                    .collect();
                if rows.is_empty() {
                    self.line(y + 45, "暂无记录");
                }
                for (i, (name, time)) in rows.iter().enumerate() {
                    let top = y + 40 + i as i32 * 48;
                    self.text([x + 12, top, w / 2, 45], name, 14, self.ink, true);
                    self.right([x + w / 2, top, w / 2 - 12, 45], time, self.muted);
                }
            }
            2 => {
                self.totals(69);
                let bw = (w / 3).clamp(220, 310);
                self.card(
                    [x, 201, bw, h - 249],
                    "解析耗时",
                    &[
                        ("平均", avg(s.sum)),
                        ("P95", ms(s.p95())),
                        ("最长", ms((n > 0).then_some(s.max))),
                        ("平均排队", avg(s.queue)),
                        ("平均等待首段", avg(s.first)),
                    ],
                );
                self.chart(
                    [x + bw + 14, 201, w - bw - 14, h - 249],
                    "分段平均解析耗时",
                    "ms",
                    |b| (b.count > 0).then(|| b.sum_ms / b.count as f64),
                );
            }
            3 => {
                self.panel([x, 69, w, 86], self.soft);
                for (i, (name, val)) in [
                    ("进程 CPU", cpu(u.and_then(|v| v.cpu))),
                    ("私有内存", private),
                    (
                        "进程句柄",
                        u.map_or_else(|| "—".into(), |v| format!("{} 个", v.handles)),
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let bx = x + 16 + i as i32 * w / 3;
                    self.text([bx, 78, w / 3 - 20, 25], name, 14, self.muted, false);
                    self.text([bx, 103, w / 3 - 20, 42], val, 22, self.ink, true);
                }
                self.title(167, "资源趋势");
                let (title, unit) = [
                    ("私有内存", "MiB"),
                    ("CPU", "%"),
                    ("进程句柄", "个"),
                    ("工作集", "MiB"),
                    ("线程", "个"),
                ][ui.metric];
                self.button([x + w - 115, 166, 115, 33], &format!("{title}  ›"), Metric);
                let bw = (w / 3).clamp(220, 310);
                let area = [x, 211, bw, h - 259];
                if let Some(v) = u {
                    self.card(
                        area,
                        "最新采样",
                        &[
                            ("工作集", mib(v.working_mb)),
                            (
                                "线程",
                                v.threads.map_or_else(|| "—".into(), |n| format!("{n} 个")),
                            ),
                            ("GDI 对象", format!("{} 个", v.gdi)),
                            ("USER 对象", format!("{} 个", v.user)),
                            ("累计读取", mib(v.read_bytes as f64 / 1048576.)),
                            ("累计写入", mib(v.write_bytes as f64 / 1048576.)),
                        ],
                    );
                } else {
                    self.card(area, "等待进程采样", &[]);
                }
                self.chart([x + bw + 14, 211, w - bw - 14, h - 259], title, unit, |b| {
                    let v = b.usage?;
                    match ui.metric {
                        0 => Some(v.private_mb),
                        1 => v.cpu,
                        2 => Some(v.handles as f64),
                        3 => Some(v.working_mb),
                        _ => v.threads.map(f64::from),
                    }
                });
            }
            _ => unreachable!(),
        }
    }
}
