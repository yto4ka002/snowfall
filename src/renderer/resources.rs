use std::f32::consts::PI;
use std::mem::ManuallyDrop;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

#[allow(dead_code)]
pub struct RenderResources {
    pub white_brush: ID2D1SolidColorBrush,
    pub mound_fill_brush: ID2D1SolidColorBrush,
    pub mound_highlight_brush: ID2D1SolidColorBrush,
    pub mound_shadow_brush: ID2D1SolidColorBrush,
    pub mound_outline_brush: ID2D1SolidColorBrush,

    // Tractor brushes
    pub tractor_body_brush: ID2D1SolidColorBrush,
    pub tractor_dark_brush: ID2D1SolidColorBrush,
    pub tractor_glass_brush: ID2D1SolidColorBrush,
    pub tractor_blade_brush: ID2D1SolidColorBrush,
    pub tractor_beacon_brush: ID2D1SolidColorBrush,
    pub tractor_smoke_brush: ID2D1SolidColorBrush,

    // Pre-rendered high-quality snowflake textures & combined 256x64 Sprite Atlas
    pub sprite_small_soft: ID2D1Bitmap1,
    pub sprite_medium_crystal: ID2D1Bitmap1,
    pub sprite_large_fluff: ID2D1Bitmap1,
    pub sprite_glitter: ID2D1Bitmap1,
    pub sprite_atlas: ID2D1Bitmap1,
}

#[inline]
fn write_premul_pixel(pixels: &mut [u8], idx: usize, white: f32, rim: f32) {
    let w = white.clamp(0.0, 1.0);
    let s = rim.clamp(0.0, 1.0);
    let a = (w + s * (1.0 - w)).clamp(0.0, 1.0);
    // Cool ice-slate rim color (R=0.45, G=0.56, B=0.74) in premultiplied BGRA
    let r = (w + 0.45 * s * (1.0 - w)).clamp(0.0, a);
    let g = (w + 0.56 * s * (1.0 - w)).clamp(0.0, a);
    let b = (w + 0.74 * s * (1.0 - w)).clamp(0.0, a);
    pixels[idx] = (b * 255.0) as u8;
    pixels[idx + 1] = (g * 255.0) as u8;
    pixels[idx + 2] = (r * 255.0) as u8;
    pixels[idx + 3] = (a * 255.0) as u8;
}

impl RenderResources {
    pub fn new(d2d_factory: &ID2D1Factory1, d2d_dc: &ID2D1DeviceContext) -> Result<Self> {
        unsafe {
            let white_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;

            let mound_fill_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.97,
                    g: 0.985,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;

            let mound_highlight_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.85,
                },
                None,
            )?;

            let mound_shadow_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.82,
                    g: 0.88,
                    b: 0.96,
                    a: 0.45,
                },
                None,
            )?;

            let mound_outline_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.48,
                    g: 0.59,
                    b: 0.75,
                    a: 0.58,
                },
                None,
            )?;

            let tractor_body_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.97,
                    g: 0.67,
                    b: 0.14,
                    a: 1.0,
                },
                None,
            )?;

            let tractor_dark_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.15,
                    g: 0.18,
                    b: 0.23,
                    a: 1.0,
                },
                None,
            )?;

            let tractor_glass_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.66,
                    g: 0.86,
                    b: 0.98,
                    a: 0.90,
                },
                None,
            )?;

            let tractor_blade_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.78,
                    g: 0.84,
                    b: 0.91,
                    a: 1.0,
                },
                None,
            )?;

            let tractor_beacon_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.42,
                    b: 0.08,
                    a: 1.0,
                },
                None,
            )?;

            let tractor_smoke_brush = d2d_dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.78,
                    g: 0.82,
                    b: 0.88,
                    a: 0.55,
                },
                None,
            )?;

            let sprite_small_soft = Self::create_soft_disc_sprite(d2d_factory, d2d_dc, 48)?;
            let sprite_medium_crystal = Self::create_crystal_sprite(d2d_factory, d2d_dc, 64)?;
            let sprite_large_fluff = Self::create_fluff_sprite(d2d_factory, d2d_dc, 64)?;
            let sprite_glitter = Self::create_glitter_sprite(d2d_factory, d2d_dc, 48)?;
            let sprite_atlas = Self::create_sprite_atlas(d2d_dc)?;

            Ok(Self {
                white_brush,
                mound_fill_brush,
                mound_highlight_brush,
                mound_shadow_brush,
                mound_outline_brush,
                tractor_body_brush,
                tractor_dark_brush,
                tractor_glass_brush,
                tractor_blade_brush,
                tractor_beacon_brush,
                tractor_smoke_brush,
                sprite_small_soft,
                sprite_medium_crystal,
                sprite_large_fluff,
                sprite_glitter,
                sprite_atlas,
            })
        }
    }

    unsafe fn create_sprite_atlas(dc: &ID2D1DeviceContext) -> Result<ID2D1Bitmap1> {
        let tile = 64u32;
        let width = tile * 4;
        let height = tile;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let center = (tile as f32 - 1.0) * 0.5;

        // Tile 0 (x: 0..64): SmallSoft
        {
            let radius = center * 0.90;
            let core_rad = radius * 0.72;
            for y in 0..tile {
                for x in 0..tile {
                    let dx = x as f32 - center;
                    let dy = y as f32 - center;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist <= radius {
                        let white = if dist <= core_rad {
                            (1.0 - dist / core_rad).clamp(0.0, 1.0).powf(1.6)
                        } else {
                            0.0
                        };
                        let rim = (1.0 - dist / radius).clamp(0.0, 1.0).powf(1.4) * 0.50;
                        let idx = ((y * width + x) * 4) as usize;
                        write_premul_pixel(&mut pixels, idx, white, rim);
                    }
                }
            }
        }

        // Tile 1 (x: 64..128): MediumCrystal
        {
            let radius = center * 0.88;
            for y in 0..tile {
                for x in 0..tile {
                    let dx = x as f32 - center;
                    let dy = y as f32 - center;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist <= radius {
                        let angle = dy.atan2(dx);
                        let sector_angle = (angle % (PI / 3.0) + PI / 3.0) % (PI / 3.0);
                        let local_angle = (sector_angle - PI / 6.0).abs();
                        let d_spine = dist * local_angle.sin();

                        let mut intensity = 0.0f32;
                        if d_spine < 1.4 {
                            intensity = (1.0 - d_spine / 1.4).max(intensity);
                        }
                        let mut rim_intensity = 0.0f32;
                        if d_spine < 3.2 {
                            rim_intensity = (1.0 - d_spine / 3.2).max(rim_intensity);
                        }
                        let r_norm = dist / radius;
                        if r_norm > 0.35 && r_norm < 0.75 {
                            let branch_dist = (r_norm - 0.55).abs();
                            if branch_dist < 0.12 && d_spine < 3.2 {
                                intensity = intensity.max(0.75 - branch_dist * 4.0);
                            }
                            if branch_dist < 0.18 && d_spine < 5.0 {
                                rim_intensity = rim_intensity.max(0.65 - branch_dist * 2.5);
                            }
                        }
                        if dist < 3.5 {
                            intensity = intensity.max(1.0 - dist / 3.5);
                        }
                        if dist < 5.5 {
                            rim_intensity = rim_intensity.max(1.0 - dist / 5.5);
                        }
                        let idx = ((y * width + (tile + x)) * 4) as usize;
                        write_premul_pixel(&mut pixels, idx, intensity, rim_intensity * 0.52);
                    }
                }
            }
        }

        // Tile 2 (x: 128..192): LargeFluff
        {
            let radius = center * 0.90;
            let sub_centers = [
                (0.0f32, 0.0f32, 0.55f32),
                (-0.35, -0.2, 0.45),
                (0.35, -0.2, 0.45),
                (0.0, 0.38, 0.48),
                (-0.3, 0.3, 0.42),
                (0.3, 0.3, 0.42),
            ];
            for y in 0..tile {
                for x in 0..tile {
                    let dx = x as f32 - center;
                    let dy = y as f32 - center;
                    let mut total_alpha = 0.0f32;
                    let mut total_rim = 0.0f32;
                    for (scx, scy, sc_rad) in &sub_centers {
                        let sx = scx * radius;
                        let sy = scy * radius;
                        let s_rad = sc_rad * radius;
                        let core_rad = s_rad * 0.78;
                        let dist = ((dx - sx) * (dx - sx) + (dy - sy) * (dy - sy)).sqrt();
                        if dist <= core_rad {
                            let falloff = (1.0 - dist / core_rad).clamp(0.0, 1.0).powf(1.4);
                            total_alpha += falloff * 0.48;
                        }
                        if dist <= s_rad {
                            let rim_falloff = (1.0 - dist / s_rad).clamp(0.0, 1.0).powf(1.2);
                            total_rim += rim_falloff * 0.35;
                        }
                    }
                    let idx = ((y * width + (tile * 2 + x)) * 4) as usize;
                    write_premul_pixel(&mut pixels, idx, total_alpha, total_rim.min(0.55));
                }
            }
        }

        // Tile 3 (x: 192..256): Glitter
        {
            let radius = center * 0.90;
            for y in 0..tile {
                for x in 0..tile {
                    let dx = (x as f32 - center).abs();
                    let dy = (y as f32 - center).abs();
                    let ray_h = if dy < 2.2 && dx <= radius {
                        (1.0 - dx / radius) * (1.0 - dy / 2.2)
                    } else {
                        0.0
                    };
                    let ray_v = if dx < 2.2 && dy <= radius {
                        (1.0 - dy / radius) * (1.0 - dx / 2.2)
                    } else {
                        0.0
                    };
                    let ray_h_rim = if dy < 4.2 && dx <= radius {
                        (1.0 - dx / radius) * (1.0 - dy / 4.2)
                    } else {
                        0.0
                    };
                    let ray_v_rim = if dx < 4.2 && dy <= radius {
                        (1.0 - dy / radius) * (1.0 - dx / 4.2)
                    } else {
                        0.0
                    };
                    let core_dist = (dx * dx + dy * dy).sqrt();
                    let core = if core_dist < 5.0 {
                        (1.0 - core_dist / 5.0).powi(2)
                    } else {
                        0.0
                    };
                    let core_rim = if core_dist < 8.0 {
                        (1.0 - core_dist / 8.0).powi(2)
                    } else {
                        0.0
                    };
                    let intensity = (ray_h + ray_v + core).clamp(0.0, 1.0);
                    let rim_intensity = (ray_h_rim + ray_v_rim + core_rim).clamp(0.0, 1.0);
                    let idx = ((y * width + (tile * 3 + x)) * 4) as usize;
                    write_premul_pixel(&mut pixels, idx, intensity, rim_intensity * 0.50);
                }
            }
        }

        let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };

        dc.CreateBitmap(
            D2D_SIZE_U { width, height },
            Some(pixels.as_ptr() as *const _),
            width * 4,
            &bitmap_props,
        )
    }

    unsafe fn create_soft_disc_sprite(
        _factory: &ID2D1Factory1,
        dc: &ID2D1DeviceContext,
        size: u32,
    ) -> Result<ID2D1Bitmap1> {
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = (size as f32 - 1.0) * 0.5;
        let radius = center * 0.92;

        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - center;
                let dy = y as f32 - center;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist <= radius {
                    let core_rad = radius * 0.72;
                    let white = if dist <= core_rad {
                        (1.0 - dist / core_rad).clamp(0.0, 1.0).powf(1.6)
                    } else {
                        0.0
                    };
                    let rim = (1.0 - dist / radius).clamp(0.0, 1.0).powf(1.4) * 0.50;

                    let idx = ((y * size + x) * 4) as usize;
                    write_premul_pixel(&mut pixels, idx, white, rim);
                }
            }
        }

        let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };

        dc.CreateBitmap(
            D2D_SIZE_U {
                width: size,
                height: size,
            },
            Some(pixels.as_ptr() as *const _),
            size * 4,
            &bitmap_props,
        )
    }

    unsafe fn create_crystal_sprite(
        _factory: &ID2D1Factory1,
        dc: &ID2D1DeviceContext,
        size: u32,
    ) -> Result<ID2D1Bitmap1> {
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = (size as f32 - 1.0) * 0.5;
        let radius = center * 0.88;

        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - center;
                let dy = y as f32 - center;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist <= radius {
                    let angle = dy.atan2(dx);
                    let sector_angle = (angle % (PI / 3.0) + PI / 3.0) % (PI / 3.0);
                    let local_angle = (sector_angle - PI / 6.0).abs();

                    let d_spine = dist * local_angle.sin();
                    let spine_w = 1.4;
                    let spine_w_rim = 3.2;

                    let mut intensity = 0.0f32;
                    if d_spine < spine_w {
                        intensity = (1.0 - d_spine / spine_w).max(intensity);
                    }

                    let mut rim_intensity = 0.0f32;
                    if d_spine < spine_w_rim {
                        rim_intensity = (1.0 - d_spine / spine_w_rim).max(rim_intensity);
                    }

                    let r_norm = dist / radius;
                    if r_norm > 0.35 && r_norm < 0.75 {
                        let branch_dist = (r_norm - 0.55).abs();
                        if branch_dist < 0.12 && d_spine < 3.2 {
                            intensity = intensity.max(0.75 - branch_dist * 4.0);
                        }
                        if branch_dist < 0.18 && d_spine < 5.0 {
                            rim_intensity = rim_intensity.max(0.65 - branch_dist * 2.5);
                        }
                    }

                    if dist < 3.5 {
                        intensity = intensity.max(1.0 - dist / 3.5);
                    }
                    if dist < 5.5 {
                        rim_intensity = rim_intensity.max(1.0 - dist / 5.5);
                    }

                    let idx = ((y * size + x) * 4) as usize;
                    write_premul_pixel(&mut pixels, idx, intensity, rim_intensity * 0.52);
                }
            }
        }

        let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };

        dc.CreateBitmap(
            D2D_SIZE_U {
                width: size,
                height: size,
            },
            Some(pixels.as_ptr() as *const _),
            size * 4,
            &bitmap_props,
        )
    }

    unsafe fn create_fluff_sprite(
        _factory: &ID2D1Factory1,
        dc: &ID2D1DeviceContext,
        size: u32,
    ) -> Result<ID2D1Bitmap1> {
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = (size as f32 - 1.0) * 0.5;
        let radius = center * 0.9;

        let sub_centers = [
            (0.0f32, 0.0f32, 0.55f32),
            (-0.35, -0.2, 0.45),
            (0.35, -0.2, 0.45),
            (0.0, 0.38, 0.48),
            (-0.3, 0.3, 0.42),
            (0.3, 0.3, 0.42),
        ];

        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - center;
                let dy = y as f32 - center;

                let mut total_alpha = 0.0f32;
                let mut total_rim = 0.0f32;
                for (scx, scy, sc_rad) in &sub_centers {
                    let sx = scx * radius;
                    let sy = scy * radius;
                    let s_rad = sc_rad * radius;
                    let core_rad = s_rad * 0.78;
                    let dist = ((dx - sx) * (dx - sx) + (dy - sy) * (dy - sy)).sqrt();
                    if dist <= core_rad {
                        let falloff = (1.0 - dist / core_rad).clamp(0.0, 1.0).powf(1.4);
                        total_alpha += falloff * 0.48;
                    }
                    if dist <= s_rad {
                        let rim_falloff = (1.0 - dist / s_rad).clamp(0.0, 1.0).powf(1.2);
                        total_rim += rim_falloff * 0.35;
                    }
                }

                let idx = ((y * size + x) * 4) as usize;
                write_premul_pixel(&mut pixels, idx, total_alpha, total_rim.min(0.55));
            }
        }

        let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };

        dc.CreateBitmap(
            D2D_SIZE_U {
                width: size,
                height: size,
            },
            Some(pixels.as_ptr() as *const _),
            size * 4,
            &bitmap_props,
        )
    }

    unsafe fn create_glitter_sprite(
        _factory: &ID2D1Factory1,
        dc: &ID2D1DeviceContext,
        size: u32,
    ) -> Result<ID2D1Bitmap1> {
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let center = (size as f32 - 1.0) * 0.5;
        let radius = center * 0.9;

        for y in 0..size {
            for x in 0..size {
                let dx = (x as f32 - center).abs();
                let dy = (y as f32 - center).abs();

                let ray_h = if dy < 2.0 && dx <= radius {
                    (1.0 - dx / radius) * (1.0 - dy / 2.0)
                } else {
                    0.0
                };

                let ray_v = if dx < 2.0 && dy <= radius {
                    (1.0 - dy / radius) * (1.0 - dx / 2.0)
                } else {
                    0.0
                };

                let ray_h_rim = if dy < 3.8 && dx <= radius {
                    (1.0 - dx / radius) * (1.0 - dy / 3.8)
                } else {
                    0.0
                };

                let ray_v_rim = if dx < 3.8 && dy <= radius {
                    (1.0 - dy / radius) * (1.0 - dx / 3.8)
                } else {
                    0.0
                };

                let core_dist = (dx * dx + dy * dy).sqrt();
                let core = if core_dist < 4.5 {
                    (1.0 - core_dist / 4.5).powi(2)
                } else {
                    0.0
                };
                let core_rim = if core_dist < 7.0 {
                    (1.0 - core_dist / 7.0).powi(2)
                } else {
                    0.0
                };

                let intensity = (ray_h + ray_v + core).clamp(0.0, 1.0);
                let rim_intensity = (ray_h_rim + ray_v_rim + core_rim).clamp(0.0, 1.0);
                let idx = ((y * size + x) * 4) as usize;
                write_premul_pixel(&mut pixels, idx, intensity, rim_intensity * 0.50);
            }
        }

        let bitmap_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: ManuallyDrop::new(None),
        };

        dc.CreateBitmap(
            D2D_SIZE_U {
                width: size,
                height: size,
            },
            Some(pixels.as_ptr() as *const _),
            size * 4,
            &bitmap_props,
        )
    }
}
