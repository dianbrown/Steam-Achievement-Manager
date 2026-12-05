use std::{ffi::c_void, ptr};
use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};

const HOST: &str = "shared.fastly.steamstatic.com";
const BODY_LIMIT: usize = 16 * 1024 * 1024;

pub enum Fetched {
    Body(Vec<u8>),
    Absent,
    Offline,
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub fn store_asset(app: u32, name: &str) -> Fetched {
    let path = wide(&format!("/store_item_assets/steam/apps/{app}/{name}"));
    unsafe {
        let session = Handle(WinHttpOpen(
            wide("SAM").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Fetched::Offline;
        }
        WinHttpSetTimeouts(session.0, 4000, 4000, 6000, 8000);
        let connect = Handle(WinHttpConnect(
            session.0,
            wide(HOST).as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ));
        if connect.0.is_null() {
            return Fetched::Offline;
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            wide("GET").as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null()
            || WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0
        {
            return Fetched::Offline;
        }
        let mut status = 0u32;
        let mut length = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&raw mut status).cast(),
            &mut length,
            ptr::null_mut(),
        ) == 0
            || status != 200
        {
            return Fetched::Absent;
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            ) == 0
            {
                return Fetched::Absent;
            }
            if read == 0 {
                return Fetched::Body(body);
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > BODY_LIMIT {
                return Fetched::Absent;
            }
        }
    }
}
