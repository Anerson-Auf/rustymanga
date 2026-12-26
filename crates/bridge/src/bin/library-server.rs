use library_bridge::{Endpoint, Link, Mode, Snapshot, host_ip, receive};
use std::{
    io,
    net::{SocketAddrV4, TcpListener},
    path::PathBuf,
};

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        eprintln!("library-server <папка аккаунта> [локальный IPv4:порт]");
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let saved = Link::path(&dir, Mode::Account);
    let endpoint = if saved.try_exists()? {
        Link::load(&dir, Mode::Account)?.endpoint
    } else {
        let addr = match args.next() {
            Some(s) => s
                .to_string_lossy()
                .parse::<SocketAddrV4>()
                .map_err(|_| io::ErrorKind::InvalidInput)?,
            None => SocketAddrV4::new(host_ip()?, 41828),
        };
        let endpoint = Endpoint::new(addr, Mode::Account)?;
        Endpoint::parse(&endpoint.encode())?;
        Link::save(&dir, endpoint.clone())?;
        endpoint
    };
    let listener = TcpListener::bind(endpoint.address)?;
    let path = dir.join("library.rmsync");
    let mut state = Snapshot::load(&path)?;
    println!(
        "RustyManga · {} · откройте account.rmkey в приложении на ПК",
        endpoint.address
    );
    for stream in listener.incoming() {
        let Ok(channel) = endpoint.accept(stream?) else {
            continue;
        };
        match receive(channel, state.clone(), true, |merged| {
            merged.store(&path)?;
            state = merged.clone();
            Ok(())
        }) {
            Ok(_) => println!("Библиотека сохранена"),
            Err(_) => eprintln!("Обмен прерван"),
        }
    }
    Ok(())
}
