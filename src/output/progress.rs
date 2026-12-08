use indicatif::{ProgressBar as IndicatifProgressBar, ProgressStyle};

pub struct ProgressBar {
    inner: IndicatifProgressBar,
}

impl ProgressBar {
    pub fn new_upload(total_size: u64) -> Self {
        let pb = IndicatifProgressBar::new(total_size);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {bytes}/{total_bytes} ({eta})",
            )
            .unwrap()
            .progress_chars("#>-"),
        );
        Self { inner: pb }
    }

    pub fn new_training(total_epochs: u32) -> Self {
        let pb = IndicatifProgressBar::new(total_epochs as u64);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} epochs ({eta})",
            )
            .unwrap()
            .progress_chars("#>-"),
        );
        Self { inner: pb }
    }

    pub fn new_eval(total: u64) -> Self {
        let pb = IndicatifProgressBar::new(total);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} images ({eta})",
            )
            .unwrap()
            .progress_chars("#>-"),
        );
        Self { inner: pb }
    }

    pub fn update(&self, current: u64) {
        self.inner.set_position(current);
    }

    pub fn finish(&self) {
        self.inner.finish_with_message("Done");
    }

    pub fn set_message(&self, msg: &str) {
        self.inner.set_message(msg.to_string());
    }
}
