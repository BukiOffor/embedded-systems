use std::thread::sleep;
use std::time::Duration;
use anyhow::Result;

use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::peripherals::Peripherals,
    nvs::EspDefaultNvsPartition,
    wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi},
};

// Import the C bindings for NAPT (Network Address and Port Translation)
use esp_idf_svc::sys::{esp_netif_napt_enable, esp_netif_t};
use esp_idf_svc::handle::RawHandle;

// We'll read the upstream WiFi credentials from environment variables 
// at compile time. You can run: `SSID="Your_Wifi" PASSWORD="Your_Password" cargo run`
const SSID: &str = env!("SSID");
const PASSWORD: &str = env!("PASSWORD");

fn main() -> Result<()> {
    // 1. Initialize the system
    // This is required to link patches to the ESP-IDF runtime properly
    esp_idf_svc::sys::link_patches();

    // Bind the standard Rust `log` crate to the ESP-IDF logging facilities
    esp_idf_svc::log::EspLogger::initialize_default();
    log::info!("Starting WiFi Booster (NAT Router) Setup...");

    // 2. Take ownership of hardware peripherals and initialize core services
    let peripherals = Peripherals::take()?;
    let sys_loop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    // 3. Initialize the WiFi driver
    // We pass the Modem peripheral, the system event loop, and the NVS partition
    let mut wifi = EspWifi::new(
        peripherals.modem,
        sys_loop,
        Some(nvs)
    )?;

    // 4. Configure both the Station (Client) and the Access Point (Host)
    
    // The Access Point configuration (The Hotspot you will connect to)
    let ap_config = AccessPointConfiguration {
        ssid: "ESP32_Repeater".try_into().unwrap(),
        ssid_hidden: false,
        auth_method: AuthMethod::WPA2Personal,
        password: "password123".try_into().unwrap(),
        max_connections: 10,
        ..Default::default()
    };

    // The Station configuration (The connection to your home router)
    let client_config = ClientConfiguration {
        ssid: SSID.try_into().unwrap(),
        password: PASSWORD.try_into().unwrap(),
        ..Default::default()
    };

    // Set the WiFi mode to Mixed (AccessPoint + Station)
    wifi.set_configuration(&Configuration::Mixed(
        client_config,
        ap_config,
    ))?;

    // 5. Start the WiFi hardware and connect to the upstream router
    log::info!("Starting WiFi hardware...");
    wifi.start()?;

    log::info!("Connecting to upstream WiFi ({SSID})...");
    wifi.connect()?;

    // 6. Wait until we get an IP address from the upstream router
    log::info!("Waiting for DHCP IP address...");
    while !wifi.is_up()? {
        sleep(Duration::from_millis(500));
    }
    
    log::info!("Connected to {SSID} successfully!");
    
    // 7. Enable NAPT (Network Address and Port Translation)
    // This is the magic step that routes traffic from the AP to the Station
    log::info!("Enabling NAPT routing...");
    
    // Get the C-pointer to the Access Point network interface
    let ap_netif = wifi.ap_netif();
    let netif_ptr = ap_netif.handle() as *mut esp_netif_t;
    
    unsafe {
        // Call the C-binding to enable NAPT on the AP interface
        let err = esp_netif_napt_enable(netif_ptr);
        if err == esp_idf_svc::sys::ESP_OK {
            log::info!("NAPT enabled successfully!");
        } else {
            log::error!("Failed to enable NAPT. Error code: {}", err);
        }
    }

    log::info!("WiFi Booster is running! Connect to 'ESP32_Repeater' with password 'password123'");

    // 8. Keep the main thread alive indefinitely
    loop {
        sleep(Duration::from_secs(10));
    }
}
