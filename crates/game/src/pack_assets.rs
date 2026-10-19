//! The asset source serving the pack's models directory. A file a model
//! references that is missing beside it (a texture shipped in a separate
//! folder) is looked up by name in the pack's `models.textures` directories.
use bevy::asset::io::{
    AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader, VecReader,
    file::FileAssetReader,
};
use std::path::{Path, PathBuf};

struct PackReader {
    models: FileAssetReader,
    fallback: Vec<PathBuf>,
}

impl AssetReader for PackReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        match self.models.read(path).await {
            Ok(reader) => Ok(Box::new(reader) as Box<dyn Reader + 'a>),
            Err(AssetReaderError::NotFound(missing)) => {
                let name = path
                    .file_name()
                    .ok_or_else(|| AssetReaderError::NotFound(missing.clone()))?;
                self.fallback
                    .iter()
                    .find_map(|dir| std::fs::read(dir.join(name)).ok())
                    .map(|bytes| Box::new(VecReader::new(bytes)) as Box<dyn Reader + 'a>)
                    .ok_or(AssetReaderError::NotFound(missing))
            }
            Err(error) => Err(error),
        }
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.models.read_meta(path).await
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        self.models.read_directory(path).await
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.models.is_directory(path).await
    }
}

/// The default asset source for `pack`: its models directory, falling back to
/// its texture directories.
pub fn source(pack: &crate::pack::Pack) -> AssetSourceBuilder {
    let models = pack.models_dir();
    let fallback = pack.texture_dirs();
    AssetSourceBuilder::new(move || {
        Box::new(PackReader {
            models: FileAssetReader::new(&models),
            fallback: fallback.clone(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::block_on;

    #[test]
    fn missing_files_fall_back_to_texture_directories() {
        let dir = std::env::temp_dir().join(format!("pack_assets_{}", std::process::id()));
        let (models, textures) = (dir.join("models/sub"), dir.join("textures"));
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(&textures).unwrap();
        std::fs::write(models.join("model.gltf"), b"model").unwrap();
        std::fs::write(textures.join("skin.png"), b"skin").unwrap();
        let reader = PackReader {
            models: FileAssetReader::new(dir.join("models")),
            fallback: vec![textures],
        };
        let read = |path: &str| {
            block_on(async {
                let mut bytes = vec![];
                let mut file = reader.read(Path::new(path)).await?;
                file.read_to_end(&mut bytes).await?;
                Ok::<_, AssetReaderError>(bytes)
            })
        };
        assert_eq!(read("sub/model.gltf").unwrap(), b"model");
        assert_eq!(read("sub/skin.png").unwrap(), b"skin");
        assert!(matches!(
            read("sub/none.png"),
            Err(AssetReaderError::NotFound(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
