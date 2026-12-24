//! Receiver for Auriol 433 MHz temperature sensors: ESP32-C3 + CC1101.

#[cfg(target_os = "espidf")]
mod device;

#[cfg(target_os = "espidf")]
mod descriptor {
    // The macro expands cfgs of esp-idf-sys in this crate.
    #![allow(unexpected_cfgs)]
    esp_idf_sys::esp_app_desc!(true);
}

#[cfg(target_os = "espidf")]
fn main() {
    esp_idf_sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = device::run() {
        log::error!("Fatal error: {error:#}. Rebooting...");
    }
    esp_idf_hal::delay::FreeRtos::delay_ms(3000);
    esp_idf_hal::reset::restart();
}

#[cfg(not(target_os = "espidf"))]
fn main() {
    println!("This firmware runs on an ESP32-C3. On the host, run ./test.");
}
