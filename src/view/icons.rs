use super::*;

impl Canvas {
    // Draw the tile now. Initials are painted with the other text after GDI+ flushes.
    pub(super) unsafe fn source_icon(
        &self,
        app: &App,
        id: &str,
        x: f32,
        y: f32,
        size: f32,
    ) -> Option<char> {
        let left = x - size / 2.;
        let top = y - size / 2.;
        if let Some(icon) = app.apps.get(id).and_then(|r| r.icon.as_ref()) {
            if icon.draw(self.0, left, top, size) {
                return None;
            }
        }
        if id == "PulseBridge" {
            app.ui.logo.draw(self, x, y, size);
            return None;
        }
        let name = apps::name(id);
        let tint = match name {
            "微信" => 0x07b85a,
            "企业微信" => 0x2883e7,
            "信息" => 0x36c65b,
            "邮件" => 0x2586ed,
            "QQ" => 0x159ae9,
            "钉钉" => 0x127af1,
            "飞书" => 0x2476de,
            "支付宝" => 0x147af4,
            "淘宝" => 0xff5913,
            "小红书" => 0xe9324d,
            "抖音" => 0x17181b,
            "WhatsApp" => 0x0cb565,
            "Telegram" => 0x259ddd,
            "Gmail" => 0xdb4437,
            "Outlook" => 0x086abd,
            _ => {
                let colors = [0x147ca2, 0x5c60c6, 0x0e8a78, 0xad5285, 0xbb6526, 0x4773bc];
                let hash = id
                    .bytes()
                    .fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
                colors[hash % colors.len()]
            }
        };
        self.panel([left, top, size, size], size * 0.28, tint, 1.);
        let k = size / 20.;
        let white = 0xffffff;
        let point = |a: f32, b: f32| (left + k * a, top + k * b);
        let line = |points: &[(f32, f32)], w: f32, c| {
            let pts: Vec<_> = points.iter().map(|&(a, b)| point(a, b)).collect();
            self.line(&pts, w * k, c);
        };
        let bubble = |cx: f32, cy: f32, r: f32, tail: f32| {
            let (u, v) = point(cx, cy);
            let mut brush = null_mut();
            gd::GdipCreateSolidFill(0xffffffff, &mut brush);
            gd::GdipFillEllipse(
                self.0,
                brush.cast(),
                u - k * r,
                v - k * r * 0.84,
                2. * k * r,
                1.68 * k * r,
            );
            gd::GdipDeleteBrush(brush.cast());
            line(
                &[
                    (cx + tail * r * 0.43, cy + r * 0.59),
                    (cx + tail * r * 0.62, cy + r * 0.91),
                ],
                0.94,
                white,
            );
        };
        match name {
            "微信" | "企业微信" => {
                bubble(8., 8.2, 5.65, -1.);
                let (u, v) = point(13., 12.1);
                self.dot(u, v, 4.86 * k, tint, 1.);
                bubble(13., 12.1, 4.57, 1.);
                for (a, b) in [(5.95, 7.2), (9.95, 7.2), (11.5, 11.4), (14.6, 11.4)] {
                    let (u, v) = point(a, b);
                    self.dot(u, v, k * 0.68, tint, 1.);
                }
            }
            "信息" => bubble(10., 9.7, 7.55, -1.),
            "邮件" | "Gmail" | "Outlook" => {
                self.panel(
                    [left + 3. * k, top + 5. * k, 14. * k, 10. * k],
                    1.4 * k,
                    white,
                    1.,
                );
                line(&[(3., 6.), (10., 11.1), (17., 6.)], 1.05, tint);
            }
            "Telegram" | "钉钉" => {
                line(
                    &[
                        (3.4, 9.5),
                        (16.2, 4.6),
                        (13.6, 15.5),
                        (8.5, 11.6),
                        (16.2, 4.6),
                        (7.1, 10.8),
                        (3.4, 9.5),
                    ],
                    1.4,
                    white,
                );
            }
            "抖音" => {
                for (d, c) in [(-0.7, 0x41ebee), (0.7, 0xf23a67), (0., white)] {
                    let (u, v) = point(8. + d, 13.4);
                    self.dot(u, v, 2.9 * k, c, 1.);
                    line(
                        &[
                            (10. + d, 13.5),
                            (10. + d, 4.),
                            (12.5 + d, 6.7),
                            (14.2 + d, 7.),
                        ],
                        2.25,
                        c,
                    );
                }
            }
            _ => {
                return Some(match name {
                    "小红书" => '红',
                    "飞书" => '飞',
                    "支付宝" => '支',
                    "淘宝" => '淘',
                    _ => name
                        .rsplit('.')
                        .find_map(|s| s.chars().find(|ch| ch.is_alphanumeric()))
                        .unwrap_or('i')
                        .to_ascii_uppercase(),
                })
            }
        }
        None
    }
}
