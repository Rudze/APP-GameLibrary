//! Sound output and microphone of the whole computer (Windows only).
//!
//! Windows has no public function to change them: `IPolicyConfig` and `IAudioPolicyConfig` are the
//! ones its own settings use.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Output,
    Microphone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Used by games and most apps.
    pub sounds: bool,
    /// Used by Discord and other call apps. Windows can have another device for them.
    pub calls: bool,
}

#[cfg(windows)]
pub use windows_impl::{devices, select};

#[cfg(not(windows))]
pub fn devices() -> Result<Vec<Device>, String> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
pub fn select(_device: &Device) -> Result<(), String> {
    Err("disponible seulement sur Windows".into())
}

#[cfg(windows)]
mod windows_impl {
    use super::{Device, Kind};
    use windows::core::{GUID, HRESULT, HSTRING, PCWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::System::WinRT::RoGetActivationFactory;
    use windows_core::{interface, IUnknown, IUnknown_Vtbl};

    const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    /// Only `set_default_endpoint` is used, the others keep its place in the table.
    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: IUnknown {
        fn get_mix_format(&self) -> HRESULT;
        fn get_device_format(&self) -> HRESULT;
        fn reset_device_format(&self) -> HRESULT;
        fn set_device_format(&self) -> HRESULT;
        fn get_processing_period(&self) -> HRESULT;
        fn set_processing_period(&self) -> HRESULT;
        fn get_share_mode(&self) -> HRESULT;
        fn set_share_mode(&self) -> HRESULT;
        fn get_property_value(&self) -> HRESULT;
        fn set_property_value(&self) -> HRESULT;
        fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    }

    /// Device chosen for one app in the Windows volume mixer. Windows 11, and 10 from 21H2.
    #[interface("ab3d4648-e242-459f-b02f-541c70306324")]
    unsafe trait IAudioPolicyConfig: IUnknown {
        // IInspectable.
        fn get_iids(&self) -> HRESULT;
        fn get_runtime_class_name(&self) -> HRESULT;
        fn get_trust_level(&self) -> HRESULT;
        fn add_ctx_volume_change(&self) -> HRESULT;
        fn remove_ctx_volume_change(&self) -> HRESULT;
        fn add_ringer_vibrate_state_changed(&self) -> HRESULT;
        fn remove_ringer_vibrate_state_changed(&self) -> HRESULT;
        fn set_volume_group_gain_for_id(&self) -> HRESULT;
        fn get_volume_group_gain_for_id(&self) -> HRESULT;
        fn get_active_volume_group_for_endpoint_id(&self) -> HRESULT;
        fn get_volume_groups_for_endpoint(&self) -> HRESULT;
        fn get_current_volume_context(&self) -> HRESULT;
        fn set_volume_group_mute_for_id(&self) -> HRESULT;
        fn get_volume_group_mute_for_id(&self) -> HRESULT;
        fn set_ringer_vibrate_state(&self) -> HRESULT;
        fn get_ringer_vibrate_state(&self) -> HRESULT;
        fn set_preferred_chat_application(&self) -> HRESULT;
        fn reset_preferred_chat_application(&self) -> HRESULT;
        fn get_preferred_chat_application(&self) -> HRESULT;
        fn get_current_chat_applications(&self) -> HRESULT;
        fn add_chat_context_changed(&self) -> HRESULT;
        fn remove_chat_context_changed(&self) -> HRESULT;
        fn set_app_endpoint(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut core::ffi::c_void) -> HRESULT;
        fn get_app_endpoint(&self, pid: u32, flow: EDataFlow, role: ERole, id: *mut *mut core::ffi::c_void) -> HRESULT;
        fn clear_all_app_endpoints(&self) -> HRESULT;
    }

    /// COM has to be ready on this thread. The window already does it: an error only says so.
    fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
        // SAFETY: plain COM calls.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
    }

    fn id(device: &IMMDevice) -> windows::core::Result<String> {
        // SAFETY: Windows gives a string that has to be freed.
        unsafe {
            let raw = device.GetId()?;
            let id = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as _));
            Ok(id)
        }
    }

    fn list() -> windows::core::Result<Vec<Device>> {
        let all = enumerator()?;
        let mut out = Vec::new();
        for (kind, flow) in [(Kind::Output, eRender), (Kind::Microphone, eCapture)] {
            // SAFETY: plain COM calls, the indexes are below the count.
            unsafe {
                let default = |role| all.GetDefaultAudioEndpoint(flow, role).and_then(|d| id(&d)).ok();
                let (sounds, calls) = (default(eConsole), default(eCommunications));
                let found = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
                for i in 0..found.GetCount()? {
                    let device = found.Item(i)?;
                    let id = id(&device)?;
                    let name = device.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&PKEY_Device_FriendlyName));
                    let name = name.map(|n| n.to_string()).unwrap_or_default();
                    let name = if name.is_empty() { "Périphérique audio".into() } else { name };
                    out.push(Device { name, kind, sounds: sounds.as_ref() == Some(&id), calls: calls.as_ref() == Some(&id), id });
                }
            }
        }
        Ok(out)
    }

    /// Devices plugged in now, outputs first.
    pub fn devices() -> Result<Vec<Device>, String> {
        list().map_err(|e| e.message())
    }

    fn app_choices() -> windows::core::Result<IAudioPolicyConfig> {
        // SAFETY: the interface is the one of this class.
        unsafe { RoGetActivationFactory(&HSTRING::from("Windows.Media.Internal.AudioPolicyConfig")) }
    }

    /// Apps set to a device of their own in the volume mixer do not follow the default one.
    fn has_app_choices() -> bool {
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Multimedia\Audio\DefaultEndpoint")
            .is_ok_and(|k| k.enum_keys().flatten().next().is_some())
    }

    /// Makes every app use this device: for sounds, music and calls (Discord uses the last one).
    pub fn select(device: &Device) -> Result<(), String> {
        let set = || -> windows::core::Result<()> {
            enumerator()?;
            let id = HSTRING::from(&device.id);
            // SAFETY: `id` lives until the end of the calls.
            unsafe {
                let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
                for role in [eConsole, eMultimedia, eCommunications] {
                    policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()?;
                }
            }
            Ok(())
        };
        set().map_err(|e| e.message())?;
        if has_app_choices() {
            // SAFETY: no argument.
            app_choices()
                .and_then(|c| unsafe { c.clear_all_app_endpoints().ok() })
                .map_err(|e| format!("certaines apps gardent leur propre réglage ({})", e.message()))?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Needs audio devices: `cargo test audio -- --ignored --nocapture`. Changes nothing.
        #[test]
        #[ignore]
        fn reads_and_sets_the_same_devices() {
            let before = devices().unwrap();
            println!("{before:#?}");
            assert!(before.iter().any(|d| d.kind == Kind::Output));
            let all = enumerator().unwrap();
            // Each role gets the device it already has.
            for flow in [eRender, eCapture] {
                for role in [eConsole, eMultimedia, eCommunications] {
                    unsafe {
                        let now = id(&all.GetDefaultAudioEndpoint(flow, role).unwrap()).unwrap();
                        println!("{flow:?} {role:?} {now}");
                        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL).unwrap();
                        policy.set_default_endpoint(PCWSTR(HSTRING::from(&now).as_ptr()), role).ok().unwrap();
                        assert!(policy.set_default_endpoint(windows::core::w!("nothing"), role).is_err());
                        assert_eq!(id(&all.GetDefaultAudioEndpoint(flow, role).unwrap()).unwrap(), now);
                    }
                }
            }
            assert_eq!(devices().unwrap(), before);
        }

        /// The device of one app: only this test's own process is changed, then put back.
        #[test]
        #[ignore]
        fn app_choice_of_this_process() {
            let device = devices().unwrap().into_iter().find(|d| d.kind == Kind::Output).unwrap();
            let path = format!(r"\\?\SWD#MMDEVAPI#{}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}", device.id);
            let (choices, pid) = (app_choices().unwrap(), std::process::id());
            let read = || unsafe {
                let mut raw = std::ptr::null_mut();
                choices.get_app_endpoint(pid, eRender, eConsole, &mut raw).ok().unwrap();
                std::mem::transmute::<_, HSTRING>(raw).to_string()
            };
            assert_eq!(read(), "");
            let wanted = HSTRING::from(&path);
            unsafe { choices.set_app_endpoint(pid, eRender, eConsole, std::mem::transmute_copy(&wanted)).ok().unwrap() };
            let after = read();
            unsafe { choices.set_app_endpoint(pid, eRender, eConsole, std::ptr::null_mut()).ok().unwrap() };
            assert_eq!(after.to_lowercase(), path.to_lowercase());
            assert_eq!(read(), "");
        }
    }
}
