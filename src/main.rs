//! 433 MHz OOK snooper: ESP32-C3 + CC1101, receive only. Modes are selected with single keys over USB serial.

#[cfg(target_os = "espidf")]
mod edges;
#[cfg(target_os = "espidf")]
mod radio;
#[cfg(target_os = "espidf")]
mod snooper;

#[cfg(target_os = "espidf")]
fn main() {
    esp_idf_sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    if let Err(error) = snooper::run() {
        log::error!("Fatal error: {error:#}. Rebooting...");
        esp_idf_hal::delay::FreeRtos::delay_ms(3000);
        esp_idf_hal::reset::restart();
    }
}

#[cfg(not(target_os = "espidf"))]
fn main() {
    println!("This firmware runs on an ESP32-C3. On the host, run ./test.");
}
