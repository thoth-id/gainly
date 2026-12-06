use thiserror::Error;

#[derive(Debug, Error)]
pub enum VideoError {
    #[error("gpu: {0}")]
    Gpu(String),
    #[error("{0}")]
    Platform(#[from] platform::PlatformError),
    #[error("source {0} is not defined")]
    UnknownSource(String),
    #[error("{0}")]
    Source(String),
}

pub type Result<T> = std::result::Result<T, VideoError>;
