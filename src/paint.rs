use windows::{
    Win32::{
        Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
                    D2D1_PIXEL_FORMAT,
                },
                D2D1_ANTIALIAS_MODE_ALIASED, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
                D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
                D2D1_TEXT_ANTIALIAS_MODE_DEFAULT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
                ID2D1StrokeStyle,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        UI::WindowsAndMessaging::GetClientRect,
    },
    core::{BOOL, HSTRING, Result, w},
};
use windows_numerics::Vector2;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn middle(self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn grow(self, by: f32) -> Self {
        Self::new(
            self.x - by,
            self.y - by,
            self.w + by * 2.0,
            self.h + by * 2.0,
        )
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub panel: u32,
    pub edge: u32,
    pub control: u32,
    pub hover: u32,
    pub line: u32,
    pub subtle: u32,
    pub text: u32,
    pub muted: u32,
    pub off: u32,
    pub thumb: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub orange: u32,
    pub green: u32,
    pub red: u32,
}

pub const DARK: Palette = Palette {
    background: 0xFF202020,
    panel: 0x0DFFFFFF,
    edge: 0x1A000000,
    control: 0x0FFFFFFF,
    hover: 0x1AFFFFFF,
    line: 0x15FFFFFF,
    subtle: 0x0FFFFFFF,
    text: 0xFFFFFFFF,
    muted: 0xC5FFFFFF,
    off: 0x8BFFFFFF,
    thumb: 0xFF454545,
    accent: 0xFF3B8CFF,
    on_accent: 0xFFFFFFFF,
    orange: 0xFFF08A3C,
    green: 0xFF6CCB5F,
    red: 0xFFFF99A4,
};

pub const LIGHT: Palette = Palette {
    background: 0xFFF3F3F3,
    panel: 0xB3FFFFFF,
    edge: 0x0F000000,
    control: 0xB3FFFFFF,
    hover: 0x80F9F9F9,
    line: 0x17000000,
    subtle: 0x0A000000,
    text: 0xE4000000,
    muted: 0x9E000000,
    off: 0x72000000,
    thumb: 0xFFFFFFFF,
    accent: 0xFF1F6FEB,
    on_accent: 0xFFFFFFFF,
    orange: 0xFFD4691A,
    green: 0xFF0F7B0F,
    red: 0xFFC42B1C,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Title,
    Section,
    Strong,
    Body,
    Value,
    Center,
    Note,
    Icon,
    Caption,
}

const STYLES: usize = 9;

pub struct Painter {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    formats: [IDWriteTextFormat; STYLES],
    round: ID2D1StrokeStyle,
    target: Option<Target>,
}

struct Target {
    render: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    size: D2D_SIZE_U,
    dpi: f32,
}

fn color(argb: u32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((argb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: channel(24),
    }
}

fn font_family(write: &IDWriteFactory, wanted: &str, fallback: &str) -> HSTRING {
    let mut collection = None;
    let found = unsafe { write.GetSystemFontCollection(&mut collection, false) };
    if let (Ok(()), Some(collection)) = (found, collection) {
        let name = HSTRING::from(wanted);
        let (mut index, mut exists) = (0, BOOL(0));
        let result = unsafe { collection.FindFamilyName(&name, &mut index, &mut exists) };
        if result.is_ok() && exists.as_bool() {
            return name;
        }
    }
    HSTRING::from(fallback)
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let family = font_family(&write, "Segoe UI Variable Text", "Segoe UI");
            let icons = font_family(&write, "Segoe Fluent Icons", "Segoe MDL2 Assets");
            let format = |family: &HSTRING,
                          size: f32,
                          weight: DWRITE_FONT_WEIGHT,
                          align: DWRITE_TEXT_ALIGNMENT,
                          wrap: bool|
             -> Result<IDWriteTextFormat> {
                let format = write.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ru-ru"),
                )?;
                format.SetTextAlignment(align)?;
                if wrap {
                    format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                } else {
                    format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                    let sign = write.CreateEllipsisTrimmingSign(&format)?;
                    format.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        },
                        &sign,
                    )?;
                }
                Ok(format)
            };
            let (normal, bold) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            let left = DWRITE_TEXT_ALIGNMENT_LEADING;
            let formats = [
                format(&family, 24.0, bold, left, false)?,
                format(&family, 12.0, bold, left, false)?,
                format(&family, 14.0, bold, left, false)?,
                format(&family, 13.5, normal, left, false)?,
                format(&family, 13.0, normal, DWRITE_TEXT_ALIGNMENT_TRAILING, false)?,
                format(&family, 13.5, normal, DWRITE_TEXT_ALIGNMENT_CENTER, false)?,
                format(&family, 13.0, normal, left, true)?,
                format(&icons, 16.0, normal, DWRITE_TEXT_ALIGNMENT_CENTER, false)?,
                format(&family, 12.0, normal, left, false)?,
            ];
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                factory,
                write,
                formats,
                round,
                target: None,
            })
        }
    }

    pub fn measure(&self, text: &str, style: Style, width: f32) -> (f32, f32) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let measured = unsafe {
            self.write
                .CreateTextLayout(&wide, &self.formats[style as usize], width, 10_000.0)
                .and_then(|layout| layout.GetMetrics(&mut metrics))
        };
        match measured {
            Ok(()) => (
                metrics.widthIncludingTrailingWhitespace.ceil(),
                metrics.height.ceil(),
            ),
            Err(_) => (width, 18.0),
        }
    }

    fn prepare(&mut self, window: HWND, scale: f32) -> Result<()> {
        let mut client = RECT::default();
        unsafe { GetClientRect(window, &mut client)? };
        let size = D2D_SIZE_U {
            width: client.right.max(1) as u32,
            height: client.bottom.max(1) as u32,
        };
        let dpi = 96.0 * scale;
        if let Some(target) = &mut self.target {
            unsafe {
                if target.size != size {
                    target.render.Resize(&size)?;
                    target.size = size;
                }
                if target.dpi != dpi {
                    target.render.SetDpi(dpi, dpi);
                    target.dpi = dpi;
                }
            }
            return Ok(());
        }
        unsafe {
            let render = self.factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: dpi,
                    dpiY: dpi,
                    ..Default::default()
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: window,
                    pixelSize: size,
                    ..Default::default()
                },
            )?;
            let brush = render.CreateSolidColorBrush(&color(0), None)?;
            self.target = Some(Target {
                render,
                brush,
                size,
                dpi,
            });
        }
        Ok(())
    }

    pub fn paint(
        &mut self,
        window: HWND,
        scale: f32,
        background: Option<u32>,
        draw: impl FnOnce(&Canvas),
    ) -> Result<()> {
        let result = self.prepare(window, scale).and_then(|()| {
            let Some(target) = &self.target else {
                return Ok(());
            };
            unsafe {
                target.render.SetTextAntialiasMode(match background {
                    Some(_) => D2D1_TEXT_ANTIALIAS_MODE_DEFAULT,
                    None => D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                });
                target.render.BeginDraw();
                target.render.Clear(Some(&color(background.unwrap_or(0))));
                draw(&Canvas {
                    painter: self,
                    target,
                });
                target.render.EndDraw(None, None)
            }
        });
        if let Err(error) = &result {
            self.target = None;
            if error.code() == D2DERR_RECREATE_TARGET {
                return Ok(());
            }
        }
        result
    }
}

pub struct Canvas<'a> {
    painter: &'a Painter,
    target: &'a Target,
}

impl Canvas<'_> {
    fn brush(&self, argb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.target.brush.SetColor(&color(argb));
            self.target.brush.SetOpacity(alpha);
        }
        &self.target.brush
    }

    pub fn clip(&self, rect: Rect, draw: impl FnOnce()) {
        unsafe {
            self.target
                .render
                .PushAxisAlignedClip(&rect.raw(), D2D1_ANTIALIAS_MODE_ALIASED);
            draw();
            self.target.render.PopAxisAlignedClip();
        }
    }

    pub fn fill(&self, rect: Rect, radius: f32, argb: u32, alpha: f32) {
        let shape = D2D1_ROUNDED_RECT {
            rect: rect.raw(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .render
                .FillRoundedRectangle(&shape, self.brush(argb, alpha));
        }
    }

    pub fn outline(&self, rect: Rect, radius: f32, width: f32, argb: u32, alpha: f32) {
        let shape = D2D1_ROUNDED_RECT {
            rect: rect.grow(-width / 2.0).raw(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .render
                .DrawRoundedRectangle(&shape, self.brush(argb, alpha), width, None);
        }
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, argb: u32, alpha: f32) {
        let shape = D2D1_ELLIPSE {
            point: Vector2 { X: x, Y: y },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .render
                .FillEllipse(&shape, self.brush(argb, alpha));
        }
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, argb: u32, alpha: f32) {
        let point = |(x, y)| Vector2 { X: x, Y: y };
        unsafe {
            self.target.render.DrawLine(
                point(from),
                point(to),
                self.brush(argb, alpha),
                width,
                &self.painter.round,
            );
        }
    }

    pub fn text(&self, text: &str, style: Style, rect: Rect, argb: u32, alpha: f32) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.target.render.DrawText(
                &wide,
                &self.painter.formats[style as usize],
                &rect.raw(),
                self.brush(argb, alpha),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}
