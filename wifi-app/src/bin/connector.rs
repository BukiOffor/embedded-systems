#![no_std]
#![no_main]

use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::{clock::CpuClock, interrupt::software::SoftwareInterruptControl, timer::timg::TimerGroup};
use esp_radio::wifi::{Config, ControllerConfig, Interface, WifiController, ap::AccessPointConfig};
use embassy_net::{Runner, StackResources};
extern crate esp_alloc;

esp_bootloader_esp_idf::esp_app_desc!();


macro_rules! mk_static {
    ($t:ty,$val:expr) => {{
        static STATIC_CELL: static_cell::StaticCell<$t> = static_cell::StaticCell::new();
        #[deny(unused_attributes)]
        let x = STATIC_CELL.uninit().write(($val));
        x
    }};
}

const SSID: &str = env!("SSID");
const PASSWORD: &str = env!("PASSWORD");

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 36 * 1024);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);

    let station_config = Config::Station(
        esp_radio::wifi::sta::StationConfig::default()
            .with_ssid(SSID)
            .with_password(PASSWORD.into()),
    );

    
    let controller_config = ControllerConfig::default().with_initial_config(station_config);
    log::info!("Starting wifi");
    let (mut controller, interfaces) = esp_radio::wifi::new(peripherals.WIFI, controller_config).unwrap();
    let station = interfaces.station;
    log::info!("Wifi configured and started!");

    let config = embassy_net::Config::dhcpv4(Default::default());
    let rng = esp_hal::rng::Rng::new();
    let seed = (rng.random() as u64) << 32 | rng.random() as u64;

    let (stack, runner) = embassy_net::new(
        station,
        config,
        mk_static!(StackResources<3>, StackResources::<3>::new()),
        seed,
    );
    log::info!("Scanning for networks ......");
    let scan_config = esp_radio::wifi::scan::ScanConfig::default().with_max(10);
    let result = controller.scan_async(&scan_config).await.unwrap();
    for ap in result {
        log::info!("{:?}", ap);
    }
    spawner.spawn(connection(controller).unwrap());
    spawner.spawn(net_task(runner).unwrap());
    stack.wait_config_up().await;

    if let Some(config) = stack.config_v4() {
        log::info!("Got IP: {}", config.address);
    }
    loop{
        log::info!("WIFI APP RUNNING");
        Timer::after(Duration::from_millis(3000)).await;
    }
}


#[embassy_executor::task]
async fn connection(mut controller: WifiController<'static>) {
    log::info!("start connection task");

    loop {
        log::info!("About to connect...");
        // Configure and start the Access Point
        let ap_config = AccessPointConfig::default()
            .with_ssid("ESP32_Hotspot")
            .with_password("12345678".into())
            .with_auth_method(esp_radio::wifi::AuthenticationMethod::Wpa2Personal);
        let sta_config = esp_radio::wifi::sta::StationConfig::default()
            .with_ssid(SSID)
            .with_password(PASSWORD.into());

        let radio_config = Config::AccessPointStation(sta_config, ap_config);
        
        controller.set_config(&radio_config).unwrap();

        match controller.connect_async().await {
            Ok(info) => {
                log::info!("Wifi connected to {:?}", info);

                // wait until we're no longer connected
                let info = controller.wait_for_disconnect_async().await.ok();
                log::info!("Disconnected: {:?}", info);
            }
            Err(e) => {
                log::info!("Failed to connect to wifi: {e:?}");
            }
        }
        Timer::after(Duration::from_millis(5000)).await
    }
}


#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, Interface<'static>>) {
    runner.run().await
}