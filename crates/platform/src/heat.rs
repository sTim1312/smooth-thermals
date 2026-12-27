//! How hot the processor and the graphics card are, in °C. Neither needs administrator rights.
use windows::core::w;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::*;

/// The graphics card, from the same place as in Task Manager. With more than one, the hottest; graphics inside the
/// processor report nothing.
pub fn gpu() -> Option<f32> {
    let mut list = D3DKMT_ENUMADAPTERS2::default();
    let mut found = vec![];
    unsafe {
        D3DKMTEnumAdapters2(&mut list).ok().ok()?;
        found.resize_with(list.NumAdapters as usize, D3DKMT_ADAPTERINFO::default);
        list.pAdapters = found.as_mut_ptr();
        D3DKMTEnumAdapters2(&mut list).ok().ok()?;
    }
    let heat = found.iter().take(list.NumAdapters as usize).map(|a| unsafe {
        let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
        let mut ask =
            D3DKMT_QUERYADAPTERINFO { hAdapter: a.hAdapter, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: &mut perf as *mut _ as _, PrivateDriverDataSize: size_of_val(&perf) as u32 };
        let known = D3DKMTQueryAdapterInfo(&mut ask).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: a.hAdapter });
        if known {
            // Tenths of a degree.
            perf.Temperature
        } else {
            0
        }
    });
    heat.max().filter(|t| *t > 0).map(|t| t as f32 / 10.0)
}

/// Windows lets only drivers read the processor's own sensors, so this is what Core Temp shares while it runs.
pub fn cpu() -> Option<f32> {
    unsafe {
        let map = OpenFileMappingW(FILE_MAP_READ.0, false, w!("CoreTempMappingObject")).ok()?;
        // Fails if there is less than this to see.
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, SHARED);
        let heat = (!view.Value.is_null()).then(|| {
            let mut b = [0u8; SHARED];
            std::ptr::copy_nonoverlapping(view.Value as *const u8, b.as_mut_ptr(), SHARED);
            let _ = UnmapViewOfFile(view);
            b
        });
        let _ = CloseHandle(map);
        hottest(&heat?)
    }
}

/// `CORE_TEMP_SHARED_DATA`: load[256], TjMax[128], cores, processors, temperature[256], …, Fahrenheit, distance to TjMax.
const SHARED: usize = 2686;
fn hottest(b: &[u8; SHARED]) -> Option<f32> {
    let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let cores = word(1536).min(256) as usize;
    let heat = (0..cores.saturating_mul(word(1540).max(1) as usize).min(256)).map(|i| {
        let t = f32::from_bits(word(1544 + i * 4));
        let t = if b[2685] != 0 { word(1024 + (i / cores).min(127) * 4) as f32 - t } else { t };
        if b[2684] != 0 {
            (t - 32.0) / 1.8
        } else {
            t
        }
    });
    heat.filter(|t| (1.0..150.0).contains(t)).reduce(f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hottest_core() {
        let shared = |heat: &[f32], fahrenheit, distance| {
            let mut b = [0u8; SHARED];
            let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            put(1024, if fahrenheit { 212 } else { 100 });
            put(1536, heat.len() as u32);
            put(1540, 1);
            heat.iter().enumerate().for_each(|(i, t)| put(1544 + i * 4, t.to_bits()));
            (b[2684], b[2685]) = (fahrenheit as u8, distance as u8);
            hottest(&b)
        };
        assert_eq!(shared(&[41.0, 56.0, 48.0], false, false), Some(56.0));
        assert_eq!(shared(&[60.0, 45.0], false, true), Some(55.0));
        assert_eq!(shared(&[122.0], true, false), Some(50.0));
        assert_eq!(shared(&[90.0], true, true), Some(50.0));
        // Not filled in yet, and nonsense.
        assert_eq!(shared(&[], false, false), None);
        assert_eq!(shared(&[0.0, f32::NAN, 900.0], false, false), None);
    }
}
