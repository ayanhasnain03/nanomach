use crate::types::Profile;

#[derive(Debug, Clone)]
pub struct DatasetProfileSpec {
    pub profile: Profile,
    pub files: usize,
    pub avg_bytes: usize,
    pub large_file_count: usize,
    pub binary_file_count: usize,
    pub duplicate_groups: usize,
    pub syntax_error_files: usize,
    pub ignored_dir_files: usize,
}

impl DatasetProfileSpec {
    pub fn for_profile(profile: Profile) -> Self {
        let files = profile.file_count();
        let avg_bytes = profile.avg_file_size_bytes();
        let scale = (files as f64 / 1000.0).max(1.0);
        Self {
            profile,
            files,
            avg_bytes,
            large_file_count: (2.0 * scale).ceil() as usize,
            binary_file_count: (5.0 * scale).ceil() as usize,
            duplicate_groups: (10.0 * scale).ceil() as usize,
            syntax_error_files: (8.0 * scale).ceil() as usize,
            ignored_dir_files: (20.0 * scale).ceil() as usize,
        }
    }
}
