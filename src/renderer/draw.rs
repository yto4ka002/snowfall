use crate::accumulation::{AccumulationSystem, SnowShelf, COLUMN_WIDTH};
use crate::particle::{DebrisKind, DebrisParticle, FlakeType, ParticleSystem};
use crate::renderer::context::RenderContext;
use crate::renderer::resources::RenderResources;
use crate::tractor::TractorSystem;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows_numerics::{Matrix3x2, Vector2};

struct CachedMound {
    fill: ID2D1PathGeometry1,
    crust: Option<ID2D1PathGeometry1>,
    puffs: Vec<(f32, f32, f32)>,
}

struct CachedShelfGeo {
    version: u64,
    last_rebuild: Instant,
    mounds: Vec<CachedMound>,
}

pub struct ShelfGeometryCache {
    factory_ptr: usize,
    entries: HashMap<isize, CachedShelfGeo>,
}

impl ShelfGeometryCache {
    pub fn new() -> Self {
        Self {
            factory_ptr: 0,
            entries: HashMap::with_capacity(16),
        }
    }
}

pub struct SpriteBatchCache {
    dc3_ptr: usize,
    batch: Option<ID2D1SpriteBatch>,
    dest_rects: Vec<D2D_RECT_F>,
    src_rects: Vec<D2D_RECT_U>,
    colors: Vec<D2D1_COLOR_F>,
    transforms: Vec<Matrix3x2>,
}

impl SpriteBatchCache {
    pub fn new() -> Self {
        Self {
            dc3_ptr: 0,
            batch: None,
            dest_rects: Vec::with_capacity(1600),
            src_rects: Vec::with_capacity(1600),
            colors: Vec::with_capacity(1600),
            transforms: Vec::with_capacity(1600),
        }
    }

    #[inline]
    fn clear_buffers(&mut self) {
        self.dest_rects.clear();
        self.src_rects.clear();
        self.colors.clear();
        self.transforms.clear();
    }

    #[inline]
    fn push(&mut self, rx: f32, ry: f32, half: f32, src: D2D_RECT_U, opacity: f32, rot: f32) {
        self.dest_rects.push(D2D_RECT_F {
            left: -half,
            top: -half,
            right: half,
            bottom: half,
        });
        self.src_rects.push(src);
        self.colors.push(D2D1_COLOR_F {
            r: opacity,
            g: opacity,
            b: opacity,
            a: opacity,
        });
        let mat = if rot != 0.0 {
            let (s, c) = rot.sin_cos();
            Matrix3x2 {
                M11: c,
                M12: s,
                M21: -s,
                M22: c,
                M31: rx,
                M32: ry,
            }
        } else {
            Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: rx,
                M32: ry,
            }
        };
        self.transforms.push(mat);
    }
}

const SRC_SMALL_SOFT: D2D_RECT_U = D2D_RECT_U { left: 1, top: 1, right: 63, bottom: 63 };
const SRC_MEDIUM_CRYSTAL: D2D_RECT_U = D2D_RECT_U { left: 65, top: 1, right: 127, bottom: 63 };
const SRC_LARGE_FLUFF: D2D_RECT_U = D2D_RECT_U { left: 129, top: 1, right: 191, bottom: 63 };
const SRC_GLITTER: D2D_RECT_U = D2D_RECT_U { left: 193, top: 1, right: 255, bottom: 63 };

pub struct DrawEngine;

impl DrawEngine {
    pub fn draw_frame(
        ctx: &RenderContext,
        resources: &RenderResources,
        particles: &ParticleSystem,
        accumulation: &AccumulationSystem,
        tractor: &TractorSystem,
        shelf_cache: &mut ShelfGeometryCache,
        sprite_cache: &mut SpriteBatchCache,
        accumulation_opacity: f32,
        occluders: Option<&[(f32, f32, f32, f32)]>,
        virtual_x: f32,
        virtual_y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> Result<()> {
        let dc = &ctx.d2d_dc;
        let factory = &ctx.d2d_factory;

        // 1. Draw Accumulated Snow Mounds on application windows (using cached local-space PathGeometry1)
        Self::draw_shelf_mounds(
            dc,
            factory,
            resources,
            accumulation,
            shelf_cache,
            tractor.active,
            accumulation_opacity,
            virtual_x,
            virtual_y,
        )?;

        // 2. Draw Snowplow Tractor clearing snow along window ledges
        Self::draw_tractor(dc, factory, resources, tractor, accumulation_opacity, virtual_x, virtual_y)?;

        // 3. Draw all Shelf Puffs, Debris & Falling Snowflakes in ONE single GPU SpriteBatch call
        if let Some(dc3) = &ctx.d2d_dc3 {
            Self::draw_all_sprites_batched(
                dc3,
                resources,
                particles,
                accumulation,
                shelf_cache,
                sprite_cache,
                accumulation_opacity,
                occluders,
                virtual_x,
                virtual_y,
                screen_w,
                screen_h,
            )?;
        } else {
            Self::draw_debris(dc, resources, &particles.debris, virtual_x, virtual_y, screen_w, screen_h)?;
            Self::draw_particles(dc, resources, particles, occluders, virtual_x, virtual_y, screen_w, screen_h)?;
        }

        Ok(())
    }

    fn draw_all_sprites_batched(
        dc3: &ID2D1DeviceContext3,
        resources: &RenderResources,
        particles: &ParticleSystem,
        accumulation: &AccumulationSystem,
        shelf_cache: &ShelfGeometryCache,
        cache: &mut SpriteBatchCache,
        accumulation_opacity: f32,
        occluders: Option<&[(f32, f32, f32, f32)]>,
        virt_x: f32,
        virt_y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> Result<()> {
        unsafe {
            let dc3_raw = dc3.as_raw() as usize;
            if cache.dc3_ptr != dc3_raw || cache.batch.is_none() {
                cache.batch = Some(dc3.CreateSpriteBatch()?);
                cache.dc3_ptr = dc3_raw;
            }

            cache.clear_buffers();

            // Shelf powder puffs on crests
            let puff_op = 0.45 * accumulation_opacity.clamp(0.15, 1.0);
            for shelf in accumulation.shelves.values() {
                if !shelf.has_snow {
                    continue;
                }
                if let Some(entry) = shelf_cache.entries.get(&shelf.id) {
                    let tx = shelf.x1 - virt_x;
                    let ty = shelf.base_y - virt_y;
                    for mound in &entry.mounds {
                        for &(px, py, puff_size) in &mound.puffs {
                            cache.push(tx + px, ty + py, puff_size, SRC_SMALL_SOFT, puff_op, 0.0);
                        }
                    }
                }
            }

            // Debris sprites
            for d in &particles.debris {
                if !d.active {
                    continue;
                }
                let rx = d.x - virt_x;
                let ry = d.y - virt_y;
                if rx < -40.0 || rx > screen_w + 40.0 || ry < -40.0 || ry > screen_h + 40.0 {
                    continue;
                }
                let (src, rot) = match d.kind {
                    DebrisKind::Chunk => (SRC_LARGE_FLUFF, d.rotation),
                    DebrisKind::MediumPellet => (SRC_MEDIUM_CRYSTAL, d.rotation),
                    DebrisKind::PowderDust => (SRC_SMALL_SOFT, 0.0),
                };
                cache.push(rx, ry, d.size, src, d.opacity, rot);
            }

            // Ambient snowflakes
            for p in &particles.particles {
                if !p.active {
                    continue;
                }
                let rx = p.x - virt_x;
                let ry = p.y - virt_y;
                if rx < -30.0 || rx > screen_w + 30.0 || ry < -30.0 || ry > screen_h + 30.0 {
                    continue;
                }
                if let Some(rects) = occluders {
                    let mut occluded = false;
                    for &(x1, x2, y1, y2) in rects {
                        if p.x >= x1 && p.x <= x2 && p.y >= y1 && p.y <= y2 {
                            occluded = true;
                            break;
                        }
                    }
                    if occluded {
                        continue;
                    }
                }
                let (src, rot) = match p.flake_type {
                    FlakeType::SmallSoft => (SRC_SMALL_SOFT, 0.0),
                    FlakeType::MediumCrystal => (SRC_MEDIUM_CRYSTAL, p.rotation),
                    FlakeType::LargeFluff => (SRC_LARGE_FLUFF, p.rotation),
                    FlakeType::Glitter => (SRC_GLITTER, p.rotation),
                };
                cache.push(rx, ry, p.size, src, p.opacity, rot);
            }

            let count = cache.dest_rects.len() as u32;
            if count > 0 {
                if let Some(batch) = &cache.batch {
                    batch.Clear();
                    batch.AddSprites(
                        count,
                        cache.dest_rects.as_ptr(),
                        Some(cache.src_rects.as_ptr()),
                        Some(cache.colors.as_ptr()),
                        Some(cache.transforms.as_ptr()),
                        std::mem::size_of::<D2D_RECT_F>() as u32,
                        std::mem::size_of::<D2D_RECT_U>() as u32,
                        std::mem::size_of::<D2D1_COLOR_F>() as u32,
                        std::mem::size_of::<Matrix3x2>() as u32,
                    )?;
                    dc3.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    dc3.DrawSpriteBatch(
                        batch,
                        0,
                        count,
                        &resources.sprite_atlas,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        D2D1_SPRITE_OPTIONS_CLAMP_TO_SOURCE_RECTANGLE,
                    );
                    dc3.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
            }
        }
        Ok(())
    }

    fn draw_particles(
        dc: &ID2D1DeviceContext,
        resources: &RenderResources,
        particles: &ParticleSystem,
        occluders: Option<&[(f32, f32, f32, f32)]>,
        virt_x: f32,
        virt_y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> Result<()> {
        unsafe {
            let mut transform_dirty = false;

            for p in &particles.particles {
                if !p.active {
                    continue;
                }

                let rx = p.x - virt_x;
                let ry = p.y - virt_y;
                if rx < -30.0 || rx > screen_w + 30.0 || ry < -30.0 || ry > screen_h + 30.0 {
                    continue;
                }

                // If snow should not fall over applications, skip snowflakes falling over open windows
                if let Some(rects) = occluders {
                    let mut occluded = false;
                    for &(x1, x2, y1, y2) in rects {
                        if p.x >= x1 && p.x <= x2 && p.y >= y1 && p.y <= y2 {
                            occluded = true;
                            break;
                        }
                    }
                    if occluded {
                        continue;
                    }
                }

                let half_size = p.size;
                let dest_rect = D2D_RECT_F {
                    left: rx - half_size,
                    top: ry - half_size,
                    right: rx + half_size,
                    bottom: ry + half_size,
                };

                let sprite = match p.flake_type {
                    FlakeType::SmallSoft => &resources.sprite_small_soft,
                    FlakeType::MediumCrystal => &resources.sprite_medium_crystal,
                    FlakeType::LargeFluff => &resources.sprite_large_fluff,
                    FlakeType::Glitter => &resources.sprite_glitter,
                };

                // Soft circular discs are radially symmetric, so skip per-particle matrix rotation for them
                let needs_rot = p.flake_type != FlakeType::SmallSoft && p.rotation.abs() > 0.02;
                if needs_rot {
                    let rot_deg = p.rotation.to_degrees();
                    let rot_mat = Matrix3x2::rotation_around(rot_deg, Vector2 { X: rx, Y: ry });
                    dc.SetTransform(&rot_mat);
                    transform_dirty = true;
                } else if transform_dirty {
                    dc.SetTransform(&Matrix3x2::identity());
                    transform_dirty = false;
                }

                dc.DrawBitmap(
                    sprite,
                    Some(&dest_rect),
                    p.opacity,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }

            if transform_dirty {
                dc.SetTransform(&Matrix3x2::identity());
            }
        }
        Ok(())
    }

    fn draw_debris(
        dc: &ID2D1DeviceContext,
        resources: &RenderResources,
        debris: &[DebrisParticle],
        virt_x: f32,
        virt_y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> Result<()> {
        unsafe {
            let mut transform_dirty = false;

            for d in debris {
                if !d.active {
                    continue;
                }

                let rx = d.x - virt_x;
                let ry = d.y - virt_y;
                if rx < -40.0 || rx > screen_w + 40.0 || ry < -40.0 || ry > screen_h + 40.0 {
                    continue;
                }

                let half_size = d.size;
                let dest_rect = D2D_RECT_F {
                    left: rx - half_size,
                    top: ry - half_size,
                    right: rx + half_size,
                    bottom: ry + half_size,
                };

                let sprite = match d.kind {
                    DebrisKind::Chunk => &resources.sprite_large_fluff,
                    DebrisKind::MediumPellet => &resources.sprite_medium_crystal,
                    DebrisKind::PowderDust => &resources.sprite_small_soft,
                };

                let needs_rot = d.kind != DebrisKind::PowderDust && d.rotation.abs() > 0.02;
                if needs_rot {
                    let rot_deg = d.rotation.to_degrees();
                    let rot_mat = Matrix3x2::rotation_around(rot_deg, Vector2 { X: rx, Y: ry });
                    dc.SetTransform(&rot_mat);
                    transform_dirty = true;
                } else if transform_dirty {
                    dc.SetTransform(&Matrix3x2::identity());
                    transform_dirty = false;
                }

                dc.DrawBitmap(
                    sprite,
                    Some(&dest_rect),
                    d.opacity,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }

            if transform_dirty {
                dc.SetTransform(&Matrix3x2::identity());
            }
        }
        Ok(())
    }

    fn draw_shelf_mounds(
        dc: &ID2D1DeviceContext,
        factory: &ID2D1Factory1,
        resources: &RenderResources,
        accumulation: &AccumulationSystem,
        shelf_cache: &mut ShelfGeometryCache,
        force_fast_rebuild: bool,
        accumulation_opacity: f32,
        virt_x: f32,
        virt_y: f32,
    ) -> Result<()> {
        let factory_raw = factory.as_raw() as usize;
        if shelf_cache.factory_ptr != factory_raw {
            shelf_cache.entries.clear();
            shelf_cache.factory_ptr = factory_raw;
        }

        if shelf_cache.entries.len() > accumulation.shelves.len() + 8 {
            shelf_cache
                .entries
                .retain(|id, _| accumulation.shelves.contains_key(id));
        }

        let now = Instant::now();
        let op = accumulation_opacity.clamp(0.15, 1.0);
        unsafe {
            resources.mound_fill_brush.SetOpacity(op);
            resources.mound_outline_brush.SetOpacity(0.62 * op);
            resources.mound_highlight_brush.SetOpacity(0.85 * op);

            let mut did_transform = false;
            for shelf in accumulation.shelves.values() {
                if !shelf.has_snow || shelf.heights.len() < 2 {
                    shelf_cache.entries.remove(&shelf.id);
                    continue;
                }

                // Batch PathGeometry tessellation to ~10Hz during gentle snow accumulation (immediate on tractor/clear)
                let need_rebuild = match shelf_cache.entries.get(&shelf.id) {
                    Some(entry) => {
                        entry.version != shelf.version
                            && (force_fast_rebuild
                                || now.duration_since(entry.last_rebuild).as_millis() >= 100)
                    }
                    None => true,
                };

                if need_rebuild {
                    let mounds = Self::build_local_mounds(factory, shelf)?;
                    shelf_cache.entries.insert(
                        shelf.id,
                        CachedShelfGeo {
                            version: shelf.version,
                            last_rebuild: now,
                            mounds,
                        },
                    );
                }

                if let Some(entry) = shelf_cache.entries.get(&shelf.id) {
                    if entry.mounds.is_empty() {
                        continue;
                    }
                    let tx = shelf.x1 - virt_x;
                    let ty = shelf.base_y - virt_y;
                    dc.SetTransform(&Matrix3x2::translation(tx, ty));
                    did_transform = true;

                    for mound in &entry.mounds {
                        dc.DrawGeometry(&mound.fill, &resources.mound_outline_brush, 1.8, None);
                        dc.FillGeometry(&mound.fill, &resources.mound_fill_brush, None);
                        if let Some(crust) = &mound.crust {
                            dc.DrawGeometry(crust, &resources.mound_highlight_brush, 0.9, None);
                        }
                    }
                }
            }

            if did_transform {
                dc.SetTransform(&Matrix3x2::identity());
            }
            resources.mound_fill_brush.SetOpacity(1.0);
            resources.mound_outline_brush.SetOpacity(1.0);
            resources.mound_highlight_brush.SetOpacity(1.0);
        }
        Ok(())
    }

    unsafe fn build_local_mounds(
        factory: &ID2D1Factory1,
        shelf: &SnowShelf,
    ) -> Result<Vec<CachedMound>> {
        let mut mounds = Vec::new();
        let num_cols = shelf.heights.len();
        let max_local_x = (shelf.x2 - shelf.x1).max(COLUMN_WIDTH);

        let min_threshold = 0.45f32;
        let mut c = 0;
        while c < num_cols {
            if shelf.heights[c] < min_threshold {
                c += 1;
                continue;
            }

            let start = c;
            let mut peak_h = shelf.heights[c];
            while c < num_cols && shelf.heights[c] >= min_threshold {
                if shelf.heights[c] > peak_h {
                    peak_h = shelf.heights[c];
                }
                c += 1;
            }
            let end = c - 1;

            if peak_h < 0.65 {
                continue;
            }

            let fill_geo = factory.CreatePathGeometry()?;
            let sink = fill_geo.Open()?;

            let left_anchor_x = (start as f32 * COLUMN_WIDTH - 2.0).max(0.0);
            let right_anchor_x = ((end + 1) as f32 * COLUMN_WIDTH + 2.0).min(max_local_x);

            sink.BeginFigure(
                Vector2 {
                    X: left_anchor_x,
                    Y: 0.0,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );

            let start_pt_x = start as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
            let start_pt_y = -shelf.heights[start];
            sink.AddLine(Vector2 {
                X: (left_anchor_x + start_pt_x) * 0.5,
                Y: start_pt_y * 0.5,
            });
            sink.AddLine(Vector2 {
                X: start_pt_x,
                Y: start_pt_y,
            });

            let mut prev_x = start_pt_x;
            let mut prev_y = start_pt_y;
            for i in (start + 1)..=end {
                let cur_x = i as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
                let cur_y = -shelf.heights[i];
                let mid_x = (prev_x + cur_x) * 0.5;
                let mid_y = (prev_y + cur_y) * 0.5;
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: Vector2 { X: prev_x, Y: prev_y },
                    point2: Vector2 { X: mid_x, Y: mid_y },
                });
                prev_x = cur_x;
                prev_y = cur_y;
            }
            sink.AddLine(Vector2 { X: prev_x, Y: prev_y });

            let end_pt_x = end as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
            let end_pt_y = -shelf.heights[end];
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: Vector2 {
                    X: (end_pt_x + right_anchor_x) * 0.5,
                    Y: end_pt_y * 0.5,
                },
                point2: Vector2 {
                    X: right_anchor_x,
                    Y: 0.0,
                },
            });

            sink.AddLine(Vector2 {
                X: left_anchor_x,
                Y: 0.0,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;

            let crust = if peak_h >= 1.6 {
                let crust_geo = factory.CreatePathGeometry()?;
                let crust_sink = crust_geo.Open()?;

                crust_sink.BeginFigure(
                    Vector2 {
                        X: start_pt_x,
                        Y: start_pt_y,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );

                let mut c_prev_x = start_pt_x;
                let mut c_prev_y = start_pt_y;
                for i in (start + 1)..=end {
                    let cur_x = i as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
                    let cur_y = -shelf.heights[i];
                    let mid_x = (c_prev_x + cur_x) * 0.5;
                    let mid_y = (c_prev_y + cur_y) * 0.5;
                    crust_sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: Vector2 { X: c_prev_x, Y: c_prev_y },
                        point2: Vector2 { X: mid_x, Y: mid_y },
                    });
                    c_prev_x = cur_x;
                    c_prev_y = cur_y;
                }
                crust_sink.AddLine(Vector2 { X: c_prev_x, Y: c_prev_y });

                crust_sink.EndFigure(D2D1_FIGURE_END_OPEN);
                crust_sink.Close()?;
                Some(crust_geo)
            } else {
                None
            };

            let mut puffs = Vec::new();
            if peak_h >= 3.0 {
                for i in start..=end {
                    let h = shelf.heights[i];
                    if h >= 2.5 && (i % 2 == 0) {
                        let px = i as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
                        let py = -h;
                        let puff_size = (h * 0.5).clamp(3.0, 7.5);
                        puffs.push((px, py, puff_size));
                    }
                }
            }

            mounds.push(CachedMound {
                fill: fill_geo,
                crust,
                puffs,
            });
        }

        Ok(mounds)
    }

    fn draw_tractor(
        dc: &ID2D1DeviceContext,
        factory: &ID2D1Factory1,
        resources: &RenderResources,
        tractor: &TractorSystem,
        accumulation_opacity: f32,
        virt_x: f32,
        virt_y: f32,
    ) -> Result<()> {
        unsafe {
            // 1. Always render active exhaust puffs in world space
            for puff in &tractor.exhaust {
                if !puff.active {
                    continue;
                }
                let t = (puff.life / puff.max_life).clamp(0.0, 1.0);
                resources.tractor_smoke_brush.SetOpacity(0.55 * (1.0 - t));
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: puff.x - virt_x,
                            Y: puff.y - virt_y,
                        },
                        radiusX: puff.size,
                        radiusY: puff.size * 0.82,
                    },
                    &resources.tractor_smoke_brush,
                );
            }
            resources.tractor_smoke_brush.SetOpacity(0.55);

            if !tractor.active || tractor.alpha <= 0.01 {
                return Ok(());
            }

            let alpha = tractor.alpha;
            resources.tractor_body_brush.SetOpacity(alpha);
            resources.tractor_dark_brush.SetOpacity(alpha);
            resources.tractor_glass_brush.SetOpacity(0.9 * alpha);
            resources.tractor_blade_brush.SetOpacity(alpha);

            let rx = tractor.x - virt_x;
            let ry = tractor.y - virt_y;
            let bounce_y = (tractor.bounce_phase).sin() * 0.55;

            let mat = Matrix3x2 {
                M11: tractor.direction,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: rx,
                M32: ry + bounce_y,
            };
            dc.SetTransform(&mat);

            // 2. Pushed snow wave right in front of the plow blade
            if tractor.snow_wave > 0.6 {
                let w_h = tractor.snow_wave.clamp(1.5, 11.5);
                let wave_ellipse = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: 25.0,
                        Y: -w_h * 0.42,
                    },
                    radiusX: 5.5,
                    radiusY: w_h * 0.52,
                };
                let op = accumulation_opacity.clamp(0.15, 1.0);
                resources.mound_outline_brush.SetOpacity(0.62 * op * alpha);
                resources.mound_fill_brush.SetOpacity(op * alpha);
                dc.DrawEllipse(&wave_ellipse, &resources.mound_outline_brush, 1.4, None);
                dc.FillEllipse(&wave_ellipse, &resources.mound_fill_brush);
                resources.mound_outline_brush.SetOpacity(1.0);
                resources.mound_fill_brush.SetOpacity(1.0);
            }

            // 3. Exhaust pipe on hood
            let exhaust_rect = D2D_RECT_F {
                left: 6.5,
                top: -25.0,
                right: 9.0,
                bottom: -18.0,
            };
            dc.FillRectangle(&exhaust_rect, &resources.tractor_dark_brush);

            // 4. Engine hood
            let hood_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: -1.0,
                    top: -18.5,
                    right: 14.5,
                    bottom: -9.5,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            dc.FillRoundedRectangle(&hood_rect, &resources.tractor_body_brush);
            dc.DrawRoundedRectangle(&hood_rect, &resources.tractor_dark_brush, 1.2, None);

            // Hood grille vents
            dc.DrawLine(
                Vector2 { X: 10.5, Y: -16.0 },
                Vector2 { X: 10.5, Y: -11.8 },
                &resources.tractor_dark_brush,
                1.0,
                None,
            );
            dc.DrawLine(
                Vector2 { X: 12.5, Y: -16.0 },
                Vector2 { X: 12.5, Y: -11.8 },
                &resources.tractor_dark_brush,
                1.0,
                None,
            );

            // Warm headlight on front
            resources.tractor_beacon_brush.SetOpacity(0.95 * alpha);
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: 14.8, Y: -13.8 },
                    radiusX: 1.8,
                    radiusY: 2.0,
                },
                &resources.tractor_beacon_brush,
            );

            // 5. Rear Cab + Window + Roof
            let cab_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: -15.5,
                    top: -25.5,
                    right: 0.5,
                    bottom: -9.5,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            dc.FillRoundedRectangle(&cab_rect, &resources.tractor_body_brush);
            dc.DrawRoundedRectangle(&cab_rect, &resources.tractor_dark_brush, 1.2, None);

            let cab_roof = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: -17.0,
                    top: -27.0,
                    right: 2.0,
                    bottom: -24.2,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            };
            dc.FillRoundedRectangle(&cab_roof, &resources.tractor_body_brush);
            dc.DrawRoundedRectangle(&cab_roof, &resources.tractor_dark_brush, 1.0, None);

            let window_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: -12.8,
                    top: -22.6,
                    right: -2.0,
                    bottom: -14.2,
                },
                radiusX: 1.2,
                radiusY: 1.2,
            };
            dc.FillRoundedRectangle(&window_rect, &resources.tractor_glass_brush);
            dc.DrawRoundedRectangle(&window_rect, &resources.tractor_dark_brush, 1.0, None);

            // 6. Blinking amber roof beacon
            let beacon_pulse = 0.55 + 0.45 * (tractor.beacon_phase).sin();
            dc.FillRectangle(
                &D2D_RECT_F {
                    left: -9.2,
                    top: -29.0,
                    right: -5.8,
                    bottom: -27.0,
                },
                &resources.tractor_dark_brush,
            );
            resources.tractor_beacon_brush.SetOpacity((0.4 + 0.6 * beacon_pulse) * alpha);
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: -7.5, Y: -30.2 },
                    radiusX: 2.3,
                    radiusY: 2.2,
                },
                &resources.tractor_beacon_brush,
            );
            if beacon_pulse > 0.65 {
                resources.tractor_beacon_brush.SetOpacity(0.28 * beacon_pulse * alpha);
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: -7.5, Y: -30.2 },
                        radiusX: 4.8,
                        radiusY: 4.5,
                    },
                    &resources.tractor_beacon_brush,
                );
            }

            // 7. Curved Front Snowplow Blade + Push Arm
            dc.DrawLine(
                Vector2 { X: 11.5, Y: -8.5 },
                Vector2 { X: 19.0, Y: -5.5 },
                &resources.tractor_dark_brush,
                2.2,
                None,
            );

            let blade_geo = factory.CreatePathGeometry()?;
            let blade_sink = blade_geo.Open()?;
            blade_sink.BeginFigure(Vector2 { X: 22.5, Y: -14.5 }, D2D1_FIGURE_BEGIN_FILLED);
            blade_sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: Vector2 { X: 18.2, Y: -7.0 },
                point2: Vector2 { X: 23.5, Y: 0.0 },
            });
            blade_sink.AddLine(Vector2 { X: 17.8, Y: -0.6 });
            blade_sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: Vector2 { X: 15.2, Y: -6.8 },
                point2: Vector2 { X: 18.2, Y: -13.5 },
            });
            blade_sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            blade_sink.Close()?;

            dc.FillGeometry(&blade_geo, &resources.tractor_blade_brush, None);
            dc.DrawGeometry(&blade_geo, &resources.tractor_dark_brush, 1.25, None);

            // 8. Spinning Tractor Wheels (Big Rear + Front)
            let rear_c = Vector2 { X: -9.5, Y: -6.8 };
            let rear_r = 6.8f32;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: rear_c,
                    radiusX: rear_r,
                    radiusY: rear_r,
                },
                &resources.tractor_dark_brush,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: rear_c,
                    radiusX: 3.1,
                    radiusY: 3.1,
                },
                &resources.tractor_body_brush,
            );
            let sc = tractor.wheel_phase.cos() * 2.8;
            let ss = tractor.wheel_phase.sin() * 2.8;
            dc.DrawLine(
                Vector2 { X: rear_c.X - sc, Y: rear_c.Y - ss },
                Vector2 { X: rear_c.X + sc, Y: rear_c.Y + ss },
                &resources.tractor_dark_brush,
                1.1,
                None,
            );
            dc.DrawLine(
                Vector2 { X: rear_c.X + ss, Y: rear_c.Y - sc },
                Vector2 { X: rear_c.X - ss, Y: rear_c.Y + sc },
                &resources.tractor_dark_brush,
                1.1,
                None,
            );

            let front_c = Vector2 { X: 10.0, Y: -4.6 };
            let front_r = 4.6f32;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: front_c,
                    radiusX: front_r,
                    radiusY: front_r,
                },
                &resources.tractor_dark_brush,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: front_c,
                    radiusX: 2.0,
                    radiusY: 2.0,
                },
                &resources.tractor_body_brush,
            );
            let fc = (tractor.wheel_phase * 1.48).cos() * 1.8;
            let fs = (tractor.wheel_phase * 1.48).sin() * 1.8;
            dc.DrawLine(
                Vector2 { X: front_c.X - fc, Y: front_c.Y - fs },
                Vector2 { X: front_c.X + fc, Y: front_c.Y + fs },
                &resources.tractor_dark_brush,
                1.0,
                None,
            );

            // Restore transform and brush opacities
            dc.SetTransform(&Matrix3x2::identity());
            resources.tractor_body_brush.SetOpacity(1.0);
            resources.tractor_dark_brush.SetOpacity(1.0);
            resources.tractor_glass_brush.SetOpacity(0.9);
            resources.tractor_blade_brush.SetOpacity(1.0);
            resources.tractor_beacon_brush.SetOpacity(1.0);
        }

        Ok(())
    }
}
