use audio_capture::list_input_devices;

pub fn run() -> anyhow::Result<()> {
    let devices = list_input_devices()?;
    if devices.is_empty() {
        println!("No input devices found.");
    } else {
        for (i, name) in devices.iter().enumerate() {
            println!("{i}: {name}");
        }
    }
    Ok(())
}
