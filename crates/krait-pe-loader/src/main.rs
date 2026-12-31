// SPDX-License-Identifier: GPL-3.0-only
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_pe_loader::{
    install_crash_handler, register_core_symbols, set_crash_image_range, PeLoader, SymbolTable,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: krait-host <pe32plus-exe>");
        std::process::exit(1);
    }

    unsafe {
        krait_kernelx::krait_kernelx_init_from_env();
    }
    install_crash_handler();

    let mut symbols = SymbolTable::new();
    register_core_symbols(&mut symbols);

    let mut image = match PeLoader::load_file(&args[1], &symbols) {
        Ok(img) => img,
        Err(err) => {
            KraitLogger::instance().log(LogChannel::Loader, LogLevel::Error, &err);
            std::process::exit(2);
        }
    };

    set_crash_image_range(image.mapped_base as u64, image.image_size as u64);

    let info_msg = format!(
        "executing PE32+ image subsystem={} resolved={} delay={} pdata={}",
        image.subsystem,
        image.resolved_import_count,
        image.delay_import_count,
        image.exception_entry_count
    );
    KraitLogger::instance().log(LogChannel::Loader, LogLevel::Info, &info_msg);

    let rc = PeLoader::execute(&image);
    if let Ok(report_path) = std::env::var("KRAIT_IMPORT_REPORT") {
        if !report_path.is_empty() {
            PeLoader::write_import_report(&mut image, &report_path);
        }
    }
    PeLoader::log_missing_import_summary(&mut image);
    std::process::exit(rc);
}
