use std::sync::LazyLock;

use mcrs_minecraft_resource::{ResourceKey, ResourceLocation};

use super::climate::{Parameter, ParameterList, ParameterPoint};
use crate::Biome;
use crate::biome_keys::*;

type BiomeKey = ResourceKey<'static, Biome>;

const VALLEY_SIZE: f32 = 0.05;
const LOW_START: f32 = 0.266_666_68;
const HIGH_START: f32 = 0.4;
const HIGH_END: f32 = 0.933_333_34;
const PEAK_START: f32 = 0.566_666_66;
const PEAK_END: f32 = 0.766_666_7;

const MIDDLE_BIOMES: [[BiomeKey; 5]; 5] = [
    [SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_PLAINS, SNOWY_TAIGA, TAIGA],
    [PLAINS, PLAINS, FOREST, TAIGA, OLD_GROWTH_SPRUCE_TAIGA],
    [FLOWER_FOREST, PLAINS, FOREST, BIRCH_FOREST, DARK_FOREST],
    [SAVANNA, SAVANNA, FOREST, JUNGLE, JUNGLE],
    [DESERT, DESERT, DESERT, DESERT, DESERT],
];

const MIDDLE_BIOMES_VARIANT: [[Option<BiomeKey>; 5]; 5] = [
    [Some(ICE_SPIKES), None, Some(SNOWY_TAIGA), None, None],
    [
        Some(DAPPLED_FOREST),
        None,
        None,
        None,
        Some(OLD_GROWTH_PINE_TAIGA),
    ],
    [
        Some(SUNFLOWER_PLAINS),
        None,
        None,
        Some(OLD_GROWTH_BIRCH_FOREST),
        None,
    ],
    [
        None,
        None,
        Some(PLAINS),
        Some(SPARSE_JUNGLE),
        Some(BAMBOO_JUNGLE),
    ],
    [None, None, None, None, None],
];

const PLATEAU_BIOMES: [[BiomeKey; 5]; 5] = [
    [
        SNOWY_PLAINS,
        SNOWY_PLAINS,
        SNOWY_PLAINS,
        SNOWY_TAIGA,
        SNOWY_TAIGA,
    ],
    [MEADOW, MEADOW, FOREST, TAIGA, OLD_GROWTH_SPRUCE_TAIGA],
    [MEADOW, MEADOW, MEADOW, MEADOW, PALE_GARDEN],
    [SAVANNA_PLATEAU, SAVANNA_PLATEAU, FOREST, FOREST, JUNGLE],
    [
        BADLANDS,
        BADLANDS,
        BADLANDS,
        WOODED_BADLANDS,
        WOODED_BADLANDS,
    ],
];

const PLATEAU_BIOMES_VARIANT: [[Option<BiomeKey>; 5]; 5] = [
    [Some(ICE_SPIKES), None, None, None, None],
    [
        Some(CHERRY_GROVE),
        None,
        Some(MEADOW),
        Some(MEADOW),
        Some(OLD_GROWTH_PINE_TAIGA),
    ],
    [
        Some(CHERRY_GROVE),
        Some(CHERRY_GROVE),
        Some(FOREST),
        Some(BIRCH_FOREST),
        None,
    ],
    [None, None, None, None, None],
    [
        Some(ERODED_BADLANDS),
        Some(ERODED_BADLANDS),
        None,
        None,
        None,
    ],
];

const SHATTERED_BIOMES: [[Option<BiomeKey>; 5]; 5] = [
    [
        Some(WINDSWEPT_GRAVELLY_HILLS),
        Some(WINDSWEPT_GRAVELLY_HILLS),
        Some(WINDSWEPT_HILLS),
        Some(WINDSWEPT_FOREST),
        Some(WINDSWEPT_FOREST),
    ],
    [
        Some(WINDSWEPT_GRAVELLY_HILLS),
        Some(WINDSWEPT_GRAVELLY_HILLS),
        Some(WINDSWEPT_HILLS),
        Some(WINDSWEPT_FOREST),
        Some(WINDSWEPT_FOREST),
    ],
    [
        Some(WINDSWEPT_HILLS),
        Some(WINDSWEPT_HILLS),
        Some(WINDSWEPT_HILLS),
        Some(WINDSWEPT_FOREST),
        Some(WINDSWEPT_FOREST),
    ],
    [None, None, None, None, None],
    [None, None, None, None, None],
];

const OCEANS: [[BiomeKey; 5]; 2] = [
    [
        DEEP_FROZEN_OCEAN,
        DEEP_COLD_OCEAN,
        DEEP_OCEAN,
        DEEP_LUKEWARM_OCEAN,
        WARM_OCEAN,
    ],
    [FROZEN_OCEAN, COLD_OCEAN, OCEAN, LUKEWARM_OCEAN, WARM_OCEAN],
];

#[derive(Clone, Copy)]
struct Cell {
    t: usize,
    h: usize,
    temperature: Parameter,
    humidity: Parameter,
    middle: BiomeKey,
    middle_variant: Option<BiomeKey>,
    plateau: BiomeKey,
    plateau_variant: Option<BiomeKey>,
    shattered: Option<BiomeKey>,
}

fn cells(temperatures: [Parameter; 5], humidities: [Parameter; 5]) -> impl Iterator<Item = Cell> {
    let rows = MIDDLE_BIOMES
        .into_iter()
        .zip(MIDDLE_BIOMES_VARIANT)
        .zip(PLATEAU_BIOMES)
        .zip(PLATEAU_BIOMES_VARIANT)
        .zip(SHATTERED_BIOMES);
    temperatures.into_iter().zip(rows).enumerate().flat_map(
        move |(
            t,
            (temperature, ((((middle, middle_variant), plateau), plateau_variant), shattered)),
        )| {
            humidities
                .into_iter()
                .zip(middle)
                .zip(middle_variant)
                .zip(plateau)
                .zip(plateau_variant)
                .zip(shattered)
                .enumerate()
                .map(
                    move |(
                        h,
                        (
                            ((((humidity, middle), middle_variant), plateau), plateau_variant),
                            shattered,
                        ),
                    )| Cell {
                        t,
                        h,
                        temperature,
                        humidity,
                        middle,
                        middle_variant,
                        plateau,
                        plateau_variant,
                        shattered,
                    },
                )
        },
    )
}

struct Builder {
    full_range: Parameter,
    temperatures: [Parameter; 5],
    humidities: [Parameter; 5],
    erosions: [Parameter; 7],
    frozen: Parameter,
    unfrozen: Parameter,
    mushroom_fields: Parameter,
    deep_ocean: Parameter,
    ocean: Parameter,
    coast: Parameter,
    inland: Parameter,
    near_inland: Parameter,
    mid_inland: Parameter,
    far_inland: Parameter,
    out: Vec<(ParameterPoint, ResourceLocation<'static>)>,
}

impl Builder {
    fn new() -> Self {
        let temperatures = [
            Parameter::span(-1.0, -0.45),
            Parameter::span(-0.45, -0.15),
            Parameter::span(-0.15, 0.2),
            Parameter::span(0.2, 0.55),
            Parameter::span(0.55, 1.0),
        ];
        Builder {
            full_range: Parameter::span(-1.0, 1.0),
            temperatures,
            humidities: [
                Parameter::span(-1.0, -0.35),
                Parameter::span(-0.35, -0.1),
                Parameter::span(-0.1, 0.1),
                Parameter::span(0.1, 0.3),
                Parameter::span(0.3, 1.0),
            ],
            erosions: [
                Parameter::span(-1.0, -0.78),
                Parameter::span(-0.78, -0.375),
                Parameter::span(-0.375, -0.2225),
                Parameter::span(-0.2225, 0.05),
                Parameter::span(0.05, 0.45),
                Parameter::span(0.45, 0.55),
                Parameter::span(0.55, 1.0),
            ],
            frozen: temperatures[0],
            unfrozen: temperatures[1].union(temperatures[4]),
            mushroom_fields: Parameter::span(-1.2, -1.05),
            deep_ocean: Parameter::span(-1.05, -0.455),
            ocean: Parameter::span(-0.455, -0.19),
            coast: Parameter::span(-0.19, -0.11),
            inland: Parameter::span(-0.11, 0.55),
            near_inland: Parameter::span(-0.11, 0.03),
            mid_inland: Parameter::span(0.03, 0.3),
            far_inland: Parameter::span(0.3, 1.0),
            out: Vec::new(),
        }
    }

    fn surface(
        &mut self,
        temperature: Parameter,
        humidity: Parameter,
        continentalness: Parameter,
        erosion: Parameter,
        weirdness: Parameter,
        biome: BiomeKey,
    ) {
        for depth in [Parameter::point(0.0), Parameter::point(1.0)] {
            self.emit(
                ParameterPoint {
                    temperature,
                    humidity,
                    continentalness,
                    erosion,
                    depth,
                    weirdness,
                    offset: super::climate::quantize_coord(0.0),
                },
                biome,
            );
        }
    }

    fn underground(
        &mut self,
        temperature: Parameter,
        humidity: Parameter,
        continentalness: Parameter,
        erosion: Parameter,
        weirdness: Parameter,
        biome: BiomeKey,
    ) {
        self.emit(
            ParameterPoint {
                temperature,
                humidity,
                continentalness,
                erosion,
                depth: Parameter::span(0.2, 0.9),
                weirdness,
                offset: super::climate::quantize_coord(0.0),
            },
            biome,
        );
    }

    fn bottom(
        &mut self,
        temperature: Parameter,
        humidity: Parameter,
        continentalness: Parameter,
        erosion: Parameter,
        weirdness: Parameter,
        biome: BiomeKey,
    ) {
        self.emit(
            ParameterPoint {
                temperature,
                humidity,
                continentalness,
                erosion,
                depth: Parameter::point(1.1),
                weirdness,
                offset: super::climate::quantize_coord(0.0),
            },
            biome,
        );
    }

    fn emit(&mut self, point: ParameterPoint, biome: BiomeKey) {
        self.out.push((point, biome.location()));
    }

    fn middle(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        if weirdness.max < 0 {
            return c.middle;
        }
        c.middle_variant.unwrap_or(c.middle)
    }

    fn badlands(&self, h: usize, weirdness: Parameter) -> BiomeKey {
        if h < 2 {
            if weirdness.max < 0 {
                BADLANDS
            } else {
                ERODED_BADLANDS
            }
        } else if h < 3 {
            BADLANDS
        } else {
            WOODED_BADLANDS
        }
    }

    fn middle_or_badlands_if_hot(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        if c.t == 4 {
            self.badlands(c.h, weirdness)
        } else {
            self.middle(c, weirdness)
        }
    }

    fn middle_or_badlands_if_hot_or_slope_if_cold(
        &self,
        c: Cell,
        weirdness: Parameter,
    ) -> BiomeKey {
        if c.t == 0 {
            self.slope(c, weirdness)
        } else {
            self.middle_or_badlands_if_hot(c, weirdness)
        }
    }

    fn maybe_windswept_savanna(
        &self,
        c: Cell,
        weirdness: Parameter,
        underlying: BiomeKey,
    ) -> BiomeKey {
        if c.t > 1 && c.h < 4 && weirdness.max >= 0 {
            WINDSWEPT_SAVANNA
        } else {
            underlying
        }
    }

    fn beach(&self, t: usize) -> BiomeKey {
        match t {
            0 => SNOWY_BEACH,
            4 => DESERT,
            _ => BEACH,
        }
    }

    fn shattered_coast(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        let underlying = if weirdness.max >= 0 {
            self.middle(c, weirdness)
        } else {
            self.beach(c.t)
        };
        self.maybe_windswept_savanna(c, weirdness, underlying)
    }

    fn plateau(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        if weirdness.max >= 0
            && let Some(variant) = c.plateau_variant
        {
            return variant;
        }
        c.plateau
    }

    fn peak(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        if c.t <= 2 {
            if weirdness.max < 0 {
                JAGGED_PEAKS
            } else {
                FROZEN_PEAKS
            }
        } else if c.t == 3 {
            STONY_PEAKS
        } else {
            self.badlands(c.h, weirdness)
        }
    }

    fn slope(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        if c.t >= 3 {
            self.plateau(c, weirdness)
        } else if c.h <= 1 {
            SNOWY_SLOPES
        } else {
            GROVE
        }
    }

    fn shattered(&self, c: Cell, weirdness: Parameter) -> BiomeKey {
        c.shattered.unwrap_or_else(|| self.middle(c, weirdness))
    }

    fn add_off_coast_biomes(&mut self) {
        let (full, mushroom) = (self.full_range, self.mushroom_fields);
        self.surface(full, full, mushroom, full, full, MUSHROOM_FIELDS);
        let [deep_oceans, oceans] = OCEANS;
        for ((temperature, deep_biome), ocean_biome) in
            self.temperatures.into_iter().zip(deep_oceans).zip(oceans)
        {
            let deep = self.deep_ocean;
            let ocean = self.ocean;
            self.surface(temperature, full, deep, full, full, deep_biome);
            self.surface(temperature, full, ocean, full, full, ocean_biome);
        }
    }

    fn add_inland_biomes(&mut self) {
        self.add_mid_slice(Parameter::span(-1.0, -HIGH_END));
        self.add_high_slice(Parameter::span(-HIGH_END, -PEAK_END));
        self.add_peaks(Parameter::span(-PEAK_END, -PEAK_START));
        self.add_high_slice(Parameter::span(-PEAK_START, -HIGH_START));
        self.add_mid_slice(Parameter::span(-HIGH_START, -LOW_START));
        self.add_low_slice(Parameter::span(-LOW_START, -VALLEY_SIZE));
        self.add_valleys(Parameter::span(-VALLEY_SIZE, VALLEY_SIZE));
        self.add_low_slice(Parameter::span(VALLEY_SIZE, LOW_START));
        self.add_mid_slice(Parameter::span(LOW_START, HIGH_START));
        self.add_high_slice(Parameter::span(HIGH_START, PEAK_START));
        self.add_peaks(Parameter::span(PEAK_START, PEAK_END));
        self.add_high_slice(Parameter::span(PEAK_END, HIGH_END));
        self.add_mid_slice(Parameter::span(HIGH_END, 1.0));
    }

    fn add_peaks(&mut self, weirdness: Parameter) {
        for c in cells(self.temperatures, self.humidities) {
            let (temperature, humidity) = (c.temperature, c.humidity);
            let middle = self.middle(c, weirdness);
            let middle_or_badlands = self.middle_or_badlands_if_hot(c, weirdness);
            let middle_or_badlands_or_slope =
                self.middle_or_badlands_if_hot_or_slope_if_cold(c, weirdness);
            let plateau = self.plateau(c, weirdness);
            let shattered = self.shattered(c, weirdness);
            let shattered_or_savanna = self.maybe_windswept_savanna(c, weirdness, shattered);
            let peak = self.peak(c, weirdness);
            let (coast, near, mid, far) = (
                self.coast,
                self.near_inland,
                self.mid_inland,
                self.far_inland,
            );
            let (e0, e1, e2, e3, e4, e5, e6) = self.erosion_septet();

            let mut surface = |continentalness, erosion, biome| {
                self.surface(
                    temperature,
                    humidity,
                    continentalness,
                    erosion,
                    weirdness,
                    biome,
                );
            };
            surface(coast.union(far), e0, peak);
            surface(coast.union(near), e1, middle_or_badlands_or_slope);
            surface(mid.union(far), e1, peak);
            surface(coast.union(near), e2.union(e3), middle);
            surface(mid.union(far), e2, plateau);
            surface(mid, e3, middle_or_badlands);
            surface(far, e3, plateau);
            surface(coast.union(far), e4, middle);
            surface(coast.union(near), e5, shattered_or_savanna);
            surface(mid.union(far), e5, shattered);
            surface(coast.union(far), e6, middle);
        }
    }

    fn add_high_slice(&mut self, weirdness: Parameter) {
        for c in cells(self.temperatures, self.humidities) {
            let (temperature, humidity) = (c.temperature, c.humidity);
            let middle = self.middle(c, weirdness);
            let middle_or_badlands = self.middle_or_badlands_if_hot(c, weirdness);
            let middle_or_badlands_or_slope =
                self.middle_or_badlands_if_hot_or_slope_if_cold(c, weirdness);
            let plateau = self.plateau(c, weirdness);
            let shattered = self.shattered(c, weirdness);
            let middle_or_savanna = self.maybe_windswept_savanna(c, weirdness, middle);
            let slope = self.slope(c, weirdness);
            let peak = self.peak(c, weirdness);
            let (coast, near, mid, far) = (
                self.coast,
                self.near_inland,
                self.mid_inland,
                self.far_inland,
            );
            let (e0, e1, e2, e3, e4, e5, e6) = self.erosion_septet();

            let mut surface = |continentalness, erosion, biome| {
                self.surface(
                    temperature,
                    humidity,
                    continentalness,
                    erosion,
                    weirdness,
                    biome,
                );
            };
            surface(coast, e0.union(e1), middle);
            surface(near, e0, slope);
            surface(mid.union(far), e0, peak);
            surface(near, e1, middle_or_badlands_or_slope);
            surface(mid.union(far), e1, slope);
            surface(coast.union(near), e2.union(e3), middle);
            surface(mid.union(far), e2, plateau);
            surface(mid, e3, middle_or_badlands);
            surface(far, e3, plateau);
            surface(coast.union(far), e4, middle);
            surface(coast.union(near), e5, middle_or_savanna);
            surface(mid.union(far), e5, shattered);
            surface(coast.union(far), e6, middle);
        }
    }

    fn add_mid_slice(&mut self, weirdness: Parameter) {
        let full = self.full_range;
        let (coast, near, mid, far) = (
            self.coast,
            self.near_inland,
            self.mid_inland,
            self.far_inland,
        );
        let (e0, e1, e2, e3, e4, e5, e6) = self.erosion_septet();
        let temperate = self.temperatures[1].union(self.temperatures[2]);
        let hot = self.temperatures[3].union(self.temperatures[4]);

        self.surface(full, full, coast, e0.union(e2), weirdness, STONY_SHORE);
        self.surface(temperate, full, near.union(far), e6, weirdness, SWAMP);
        self.surface(hot, full, near.union(far), e6, weirdness, MANGROVE_SWAMP);

        for c in cells(self.temperatures, self.humidities) {
            let (temperature, humidity) = (c.temperature, c.humidity);
            let middle = self.middle(c, weirdness);
            let middle_or_badlands = self.middle_or_badlands_if_hot(c, weirdness);
            let middle_or_badlands_or_slope =
                self.middle_or_badlands_if_hot_or_slope_if_cold(c, weirdness);
            let shattered = self.shattered(c, weirdness);
            let plateau = self.plateau(c, weirdness);
            let beach = self.beach(c.t);
            let middle_or_savanna = self.maybe_windswept_savanna(c, weirdness, middle);
            let shattered_coast = self.shattered_coast(c, weirdness);
            let slope = self.slope(c, weirdness);

            let mut surface = |continentalness, erosion, biome| {
                self.surface(
                    temperature,
                    humidity,
                    continentalness,
                    erosion,
                    weirdness,
                    biome,
                );
            };
            surface(near.union(far), e0, slope);
            surface(near.union(mid), e1, middle_or_badlands_or_slope);
            surface(far, e1, if c.t == 0 { slope } else { plateau });
            surface(near, e2, middle);
            surface(mid, e2, middle_or_badlands);
            surface(far, e2, plateau);
            surface(coast.union(near), e3, middle);
            surface(mid.union(far), e3, middle_or_badlands);
            if weirdness.max < 0 {
                surface(coast, e4, beach);
                surface(near.union(far), e4, middle);
            } else {
                surface(coast.union(far), e4, middle);
            }
            surface(coast, e5, shattered_coast);
            surface(near, e5, middle_or_savanna);
            surface(mid.union(far), e5, shattered);
            if weirdness.max < 0 {
                surface(coast, e6, beach);
            } else {
                surface(coast, e6, middle);
            }
            if c.t == 0 {
                surface(near.union(far), e6, middle);
            }
        }
    }

    fn add_low_slice(&mut self, weirdness: Parameter) {
        let full = self.full_range;
        let (coast, near, mid, far) = (
            self.coast,
            self.near_inland,
            self.mid_inland,
            self.far_inland,
        );
        let (e0, e1, e2, e3, e4, e5, e6) = self.erosion_septet();
        let temperate = self.temperatures[1].union(self.temperatures[2]);
        let hot = self.temperatures[3].union(self.temperatures[4]);

        self.surface(full, full, coast, e0.union(e2), weirdness, STONY_SHORE);
        self.surface(temperate, full, near.union(far), e6, weirdness, SWAMP);
        self.surface(hot, full, near.union(far), e6, weirdness, MANGROVE_SWAMP);

        for c in cells(self.temperatures, self.humidities) {
            let (temperature, humidity) = (c.temperature, c.humidity);
            let middle = self.middle(c, weirdness);
            let middle_or_badlands = self.middle_or_badlands_if_hot(c, weirdness);
            let middle_or_badlands_or_slope =
                self.middle_or_badlands_if_hot_or_slope_if_cold(c, weirdness);
            let beach = self.beach(c.t);
            let middle_or_savanna = self.maybe_windswept_savanna(c, weirdness, middle);
            let shattered_coast = self.shattered_coast(c, weirdness);

            let mut surface = |continentalness, erosion, biome| {
                self.surface(
                    temperature,
                    humidity,
                    continentalness,
                    erosion,
                    weirdness,
                    biome,
                );
            };
            surface(near, e0.union(e1), middle_or_badlands);
            surface(mid.union(far), e0.union(e1), middle_or_badlands_or_slope);
            surface(near, e2.union(e3), middle);
            surface(mid.union(far), e2.union(e3), middle_or_badlands);
            surface(coast, e3.union(e4), beach);
            surface(near.union(far), e4, middle);
            surface(coast, e5, shattered_coast);
            surface(near, e5, middle_or_savanna);
            surface(mid.union(far), e5, middle);
            surface(coast, e6, beach);
            if c.t == 0 {
                surface(near.union(far), e6, middle);
            }
        }
    }

    fn add_valleys(&mut self, weirdness: Parameter) {
        let full = self.full_range;
        let (frozen, unfrozen) = (self.frozen, self.unfrozen);
        let (coast, near, inland, mid, far) = (
            self.coast,
            self.near_inland,
            self.inland,
            self.mid_inland,
            self.far_inland,
        );
        let (e0, e1, e2, _e3, _e4, e5, e6) = self.erosion_septet();
        let cold_shore = if weirdness.max < 0 {
            STONY_SHORE
        } else {
            FROZEN_RIVER
        };
        let warm_shore = if weirdness.max < 0 {
            STONY_SHORE
        } else {
            RIVER
        };

        let temperate = self.temperatures[1].union(self.temperatures[2]);
        let hot = self.temperatures[3].union(self.temperatures[4]);
        let mut surface = |temperature, continentalness, erosion, biome| {
            self.surface(
                temperature,
                full,
                continentalness,
                erosion,
                weirdness,
                biome,
            );
        };
        surface(frozen, coast, e0.union(e1), cold_shore);
        surface(unfrozen, coast, e0.union(e1), warm_shore);
        surface(frozen, near, e0.union(e1), FROZEN_RIVER);
        surface(unfrozen, near, e0.union(e1), RIVER);
        surface(frozen, coast.union(far), e2.union(e5), FROZEN_RIVER);
        surface(unfrozen, coast.union(far), e2.union(e5), RIVER);
        surface(frozen, coast, e6, FROZEN_RIVER);
        surface(unfrozen, coast, e6, RIVER);
        surface(temperate, inland.union(far), e6, SWAMP);
        surface(hot, inland.union(far), e6, MANGROVE_SWAMP);
        surface(frozen, inland.union(far), e6, FROZEN_RIVER);

        for c in cells(self.temperatures, self.humidities) {
            let (temperature, humidity) = (c.temperature, c.humidity);
            let middle_or_badlands = self.middle_or_badlands_if_hot(c, weirdness);
            self.surface(
                temperature,
                humidity,
                mid.union(far),
                e0.union(e1),
                weirdness,
                middle_or_badlands,
            );
        }
    }

    fn add_underground_biomes(&mut self) {
        let full = self.full_range;
        let (coast, inland) = (self.coast, self.inland);
        let (e0, e1, _e2, _e3, _e4, e5, e6) = self.erosion_septet();
        self.underground(
            full,
            Parameter::span(-1.0, 0.7),
            Parameter::span(0.8, 1.0),
            full,
            full,
            DRIPSTONE_CAVES,
        );
        self.underground(
            full,
            Parameter::span(0.7, 1.0),
            full,
            full,
            full,
            LUSH_CAVES,
        );
        self.underground(
            full,
            Parameter::span(-1.0, 0.7),
            coast.union(inland),
            e5.union(e6),
            Parameter::span(-1.1, -0.85),
            SULFUR_CAVES,
        );
        self.bottom(full, full, full, e0.union(e1), full, DEEP_DARK);
        self.underground(
            Parameter::span(-1.0, -0.8),
            Parameter::span(-1.0, 0.7),
            self.deep_ocean.union(self.ocean),
            full,
            Parameter::span(0.5, 1.1),
            ICE_CAVES,
        );
    }

    fn erosion_septet(
        &self,
    ) -> (
        Parameter,
        Parameter,
        Parameter,
        Parameter,
        Parameter,
        Parameter,
        Parameter,
    ) {
        let e = self.erosions;
        (e[0], e[1], e[2], e[3], e[4], e[5], e[6])
    }
}

pub fn overworld_parameter_list() -> &'static ParameterList<ResourceLocation<'static>> {
    static LIST: LazyLock<ParameterList<ResourceLocation<'static>>> = LazyLock::new(|| {
        let mut builder = Builder::new();
        builder.add_off_coast_biomes();
        builder.add_inland_biomes();
        builder.add_underground_biomes();
        ParameterList::new(builder.out)
    });
    &LIST
}

pub fn nether_parameter_list() -> &'static ParameterList<ResourceLocation<'static>> {
    static LIST: LazyLock<ParameterList<ResourceLocation<'static>>> = LazyLock::new(|| {
        let point = Parameter::point(0.0);
        let entry = |temperature: Parameter, humidity: Parameter, offset: f32, biome: BiomeKey| {
            (
                ParameterPoint {
                    temperature,
                    humidity,
                    continentalness: point,
                    erosion: point,
                    depth: point,
                    weirdness: point,
                    offset: super::climate::quantize_coord(offset),
                },
                biome.location(),
            )
        };
        ParameterList::new(vec![
            entry(point, point, 0.0, NETHER_WASTES),
            entry(
                Parameter::point(0.0),
                Parameter::point(-0.5),
                0.0,
                SOUL_SAND_VALLEY,
            ),
            entry(
                Parameter::point(0.4),
                Parameter::point(0.0),
                0.0,
                CRIMSON_FOREST,
            ),
            entry(
                Parameter::point(0.0),
                Parameter::point(0.5),
                0.375,
                WARPED_FOREST,
            ),
            entry(
                Parameter::point(-0.5),
                Parameter::point(0.0),
                0.175,
                BASALT_DELTAS,
            ),
        ])
    });
    &LIST
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::TargetPoint;
    use std::collections::BTreeSet;

    #[test]
    fn the_table_names_exactly_the_biomes_with_overworld_carvers() {
        let with_overworld_carvers: BTreeSet<String> = mcrs_minecraft_worldgen_testing::registry::<
            mcrs_minecraft_biome_file::BiomeFile<mcrs_minecraft_registries::Named>,
        >("biome")
        .into_iter()
        .filter(|(_, biome)| match &biome.carvers {
            mcrs_minecraft_registries::KeySet::List(carvers) => carvers
                .iter()
                .any(|carver| carver.location() == crate::carver_keys::CAVE.location()),
            mcrs_minecraft_registries::KeySet::Tag(tag) => {
                panic!("a biome names the carver tag #{}", tag.location())
            }
        })
        .map(|(id, _)| id.as_str().to_owned())
        .collect();

        let table = overworld_parameter_list();
        assert_eq!(table.len(), 7595);
        let named: BTreeSet<String> = table
            .values()
            .iter()
            .map(|(_, biome)| biome.to_string())
            .collect();
        assert_eq!(named.len(), 57);
        assert_eq!(named, with_overworld_carvers);
    }

    struct Landing {
        climate: TargetPoint,
        biome: BiomeKey,
    }

    #[test]
    fn the_climate_search_lands_on_the_expected_biomes() {
        let table = overworld_parameter_list();
        let landings = [
            Landing {
                climate: TargetPoint::new(-0.8, 0.0, -1.1, 0.0, 0.0, 0.0),
                biome: crate::biome_keys::MUSHROOM_FIELDS,
            },
            Landing {
                climate: TargetPoint::new(-0.8, 0.0, -0.8, 0.0, 0.0, 0.0),
                biome: crate::biome_keys::DEEP_FROZEN_OCEAN,
            },
            Landing {
                climate: TargetPoint::new(0.8, 0.0, -0.8, 0.0, 0.0, 0.0),
                biome: crate::biome_keys::WARM_OCEAN,
            },
            Landing {
                climate: TargetPoint::new(-0.8, 0.0, -0.3, 0.0, 0.0, 0.0),
                biome: crate::biome_keys::FROZEN_OCEAN,
            },
            Landing {
                climate: TargetPoint::new(0.0, 0.0, 0.0, -0.9, 1.1, 0.0),
                biome: crate::biome_keys::DEEP_DARK,
            },
            Landing {
                climate: TargetPoint::new(0.0, 0.8, 0.0, 0.0, 0.5, 0.0),
                biome: crate::biome_keys::LUSH_CAVES,
            },
            Landing {
                climate: TargetPoint::new(0.0, 0.0, 0.9, 0.0, 0.5, 0.0),
                biome: crate::biome_keys::DRIPSTONE_CAVES,
            },
            Landing {
                climate: TargetPoint::new(0.8, 0.0, 0.5, 0.3, 0.0, -0.5),
                biome: crate::biome_keys::DESERT,
            },
            Landing {
                climate: TargetPoint::new(-0.9, 0.0, -0.5, 0.0, 0.5, 0.8),
                biome: crate::biome_keys::ICE_CAVES,
            },
            Landing {
                climate: TargetPoint::new(-0.8, -0.8, 0.2, 0.2, 0.0, -0.2),
                biome: crate::biome_keys::SNOWY_PLAINS,
            },
            Landing {
                climate: TargetPoint::new(-0.8, -0.8, 0.2, 0.2, 0.0, 0.2),
                biome: crate::biome_keys::ICE_SPIKES,
            },
        ];
        for landing in landings {
            let expected = landing.biome.location();
            assert_eq!(
                table.find_value(landing.climate),
                Some(&expected),
                "the climate that should land on {expected}"
            );
        }
    }

    #[test]
    fn the_nether_table_is_the_five_reference_entries() {
        let table = nether_parameter_list();
        assert_eq!(table.len(), 5);
        let at = |temperature, humidity| {
            *table
                .find_value(TargetPoint::new(temperature, humidity, 0.0, 0.0, 0.0, 0.0))
                .unwrap()
        };
        assert_eq!(at(0.0, 0.0), crate::biome_keys::NETHER_WASTES.location());
        assert_eq!(
            at(0.0, -0.5),
            crate::biome_keys::SOUL_SAND_VALLEY.location()
        );
        assert_eq!(at(0.4, 0.0), crate::biome_keys::CRIMSON_FOREST.location());
        assert_eq!(at(0.0, 0.5), crate::biome_keys::WARPED_FOREST.location());
        assert_eq!(at(-0.5, 0.0), crate::biome_keys::BASALT_DELTAS.location());
    }
}
