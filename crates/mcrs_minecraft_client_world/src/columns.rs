use mcrs_minecraft_core::BoundingBox;
use mcrs_voxel::{BlockPos, SectionPos};

use crate::column::Column;
use crate::extent::Extent;
use crate::section::Section;

pub trait Columns {
    fn extent(&self) -> Option<Extent>;

    fn column(&self, sx: i32, sz: i32) -> Option<&Column>;

    #[inline]
    fn stored_section(&self, at: SectionPos) -> Option<&Section> {
        self.column(at.x, at.z)?.section(at.y)
    }
}

pub(crate) fn column_bounds(extent: Option<Extent>) -> BoundingBox {
    let (min_y, max_y) = extent.map_or((0, -1), |extent| {
        let min_y = extent.min_section_y * SectionPos::SIZE as i32;
        (
            min_y,
            min_y + (extent.sections * SectionPos::SIZE) as i32 - 1,
        )
    });
    BoundingBox {
        min: BlockPos::new(i32::MIN, min_y, i32::MIN),
        max: BlockPos::new(i32::MAX, max_y, i32::MAX),
    }
}

macro_rules! column_volume {
    ($store:ty) => {
        impl ::mcrs_minecraft_volume::Volume for $store {
            fn bounds(&self) -> ::mcrs_minecraft_core::BoundingBox {
                $crate::columns::column_bounds($crate::columns::Columns::extent(self))
            }

            fn access(&self, at: ::mcrs_voxel::SectionPos) -> ::mcrs_minecraft_volume::Access {
                let inside = $crate::columns::Columns::extent(self).is_some_and(|extent| {
                    (extent.min_section_y..extent.min_section_y + extent.sections as i32)
                        .contains(&at.y)
                });
                if !inside {
                    ::mcrs_minecraft_volume::Access::Outside
                } else if $crate::columns::Columns::column(self, at.x, at.z).is_some() {
                    ::mcrs_minecraft_volume::Access::Read
                } else {
                    ::mcrs_minecraft_volume::Access::Unloaded
                }
            }
        }

        impl ::mcrs_minecraft_volume::BlockVolume for $store {
            type Section<'a> = ::mcrs_minecraft_volume::DenseSection<'a>;

            #[inline]
            fn section(
                &self,
                at: ::mcrs_voxel::SectionPos,
            ) -> Result<
                ::mcrs_minecraft_volume::DenseSection<'_>,
                ::mcrs_minecraft_volume::Unavailable,
            > {
                ::mcrs_minecraft_volume::Volume::access(self, at).check_read()?;
                Ok($crate::columns::Columns::stored_section(self, at)
                    .map_or(::mcrs_minecraft_volume::DenseSection::air(), |section| {
                        ::mcrs_minecraft_volume::DenseSection(&section.blocks)
                    }))
            }
        }

        impl ::mcrs_minecraft_volume::SectionVolume for $store {}

        impl ::mcrs_minecraft_volume::LightVolume for $store {
            #[inline]
            fn light(
                &self,
                at: ::mcrs_voxel::BlockPos,
            ) -> Result<u8, ::mcrs_minecraft_volume::Unavailable> {
                let section = ::mcrs_voxel::SectionPos::from(at);
                let column = $crate::columns::Columns::column(self, section.x, section.z)
                    .ok_or(::mcrs_minecraft_volume::Unavailable::Unloaded)?;
                Ok(column.light(section.y, ::mcrs_voxel::LocalPos::from(at).index()))
            }
        }

        impl ::mcrs_minecraft_volume::BiomeVolume for $store {
            fn biome_at(
                &self,
                at: ::mcrs_voxel::BlockPos,
            ) -> Result<u16, ::mcrs_minecraft_volume::Unavailable> {
                let section = ::mcrs_voxel::SectionPos::from(at);
                ::mcrs_minecraft_volume::Volume::access(self, section).check_read()?;
                let cell = ::mcrs_voxel::LocalPos::from(at);
                Ok($crate::columns::Columns::stored_section(self, section)
                    .map_or(0, |stored| u16::from(stored.biomes.get_local(cell))))
            }
        }
    };
}

pub(crate) use column_volume;
