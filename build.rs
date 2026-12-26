use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => windows_resources(),
        Ok("macos") => macos_services(),
        _ => {}
    }
}

fn windows_resources() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/DiffLens.manifest");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = format!(
        "{}.{}.{}.0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let manifest = fs::read_to_string("assets/DiffLens.manifest")
        .unwrap()
        .replace("@VERSION@", &version);
    let resource = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Supply the manifest in the .res so link.exe and rust-lld use the same one.
        println!("cargo:rustc-link-arg-bin=difflens=/MANIFEST:NO");
        let res = out.join("difflens.res");
        let ico = fs::read("assets/icon.ico").unwrap();
        fs::write(&res, application_resources(&ico, manifest.as_bytes())).unwrap();
        res
    } else {
        let rc = out.join("difflens.rc");
        let obj = out.join("difflens.o");
        fs::write(out.join("DiffLens.manifest"), manifest).unwrap();
        fs::write(
            &rc,
            "1 ICON \"assets/icon.ico\"\n1 24 \"DiffLens.manifest\"\n",
        )
        .unwrap();
        println!("cargo:rerun-if-env-changed=WINDRES");
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let status = Command::new(tool)
            .arg("-I")
            .arg(&out)
            .arg(rc)
            .args(["-O", "coff", "-o"])
            .arg(&obj)
            .status()
            .expect("MinGW windres required");
        assert!(status.success(), "compiling Windows resources failed");
        obj
    };
    println!("cargo:rustc-link-arg-bin=difflens={}", resource.display());
}

fn application_resources(ico: &[u8], manifest: &[u8]) -> Vec<u8> {
    // A .res starts with a null record. Each numeric resource has a 32-byte
    // header, language-neutral data and padding to the next DWORD boundary.
    let mut res = Vec::new();
    let mut record = |kind: u16, id: u16, data: &[u8]| {
        let mut header = [0u8; 32];
        header[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
        header[4] = 32;
        header[8..10].copy_from_slice(&0xffffu16.to_le_bytes());
        header[10..12].copy_from_slice(&kind.to_le_bytes());
        header[12..14].copy_from_slice(&0xffffu16.to_le_bytes());
        header[14..16].copy_from_slice(&id.to_le_bytes());
        if kind != 0 {
            header[20..22].copy_from_slice(&0x1030u16.to_le_bytes()); // movable, pure, discardable
        }
        res.extend_from_slice(&header);
        res.extend_from_slice(data);
        res.resize(res.len().next_multiple_of(4), 0);
    };
    record(0, 0, &[]);
    assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    assert!(count > 0);
    let mut group = ico[..6].to_vec();
    for id in 1..=count {
        let entry = &ico[6 + usize::from(id - 1) * 16..];
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        record(3, id, &ico[offset..offset + len]); // RT_ICON
        // RT_GROUP_ICON uses a resource ID in place of each ICO file offset.
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    record(14, 1, &group);
    record(24, 1, manifest); // RT_MANIFEST for process creation
    res
}

fn macos_services() {
    println!("cargo:rerun-if-changed=macos/services.m");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("services.o");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("unsupported macOS architecture"),
    };
    let status = Command::new("xcrun")
        .args(["clang", "-arch", arch, "-fobjc-arc"])
        .args(["-c", "macos/services.m", "-o"])
        .arg(&out)
        .status()
        .expect("Xcode Command Line Tools required");
    assert!(status.success(), "building Finder integration failed");
    println!("cargo:rustc-link-arg={}", out.display());
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreText");
    println!("cargo:rustc-link-lib=framework=Security");
}
