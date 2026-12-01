//! Sélection d'une zone de l'écran à la souris.
//!
//! Un calque sombre semi-transparent couvre tout le bureau virtuel (tous les écrans) ; on
//! trace un rectangle en glissant, Échap ou clic droit annule. Dessin GDI en double
//! tampon (pas de scintillement, même en 4K). Coordonnées renvoyées en pixels physiques
//! du bureau virtuel : l'appelant doit être « DPI-aware » par écran (c'est le cas de
//! 36Wallpapers grâce à son manifeste).

use std::cell::RefCell;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DT_CENTER,
    DT_SINGLELINE, DT_TOP, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect,
    InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, IDC_CROSS, LWA_ALPHA, LoadCursorW, MSG, RegisterClassExW, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetForegroundWindow,
    SetLayeredWindowAttributes, ShowWindow, TranslateMessage, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::monitors::PixelRect;

const CLASS: PCWSTR = w!("36WallpapersZone");
/// Taille minimale d'une zone (évite les zones d'un pixel sur un simple clic).
const MIN_SIZE: i32 = 32;

#[derive(Debug, Default)]
struct Selection {
    start: Option<POINT>,
    current: POINT,
    /// `Some(résultat)` quand la sélection est terminée (validée ou annulée).
    done: Option<Option<RECT>>,
    hint: Vec<u16>,
}

thread_local! {
    static STATE: RefCell<Selection> = RefCell::new(Selection::default());
}

/// Affiche le calque et attend une sélection. `None` si l'utilisateur annule.
/// Bloquant (boucle de messages modale) : à appeler depuis le thread de l'interface.
pub fn select_region(hint: &str) -> Option<PixelRect> {
    STATE.with(|s| {
        *s.borrow_mut() = Selection {
            hint: hint.encode_utf16().collect(),
            ..Selection::default()
        };
    });
    // SAFETY: appels Win32 standards ; la fenêtre est créée, utilisée et détruite sur ce
    // thread, et la boucle de messages ne rend la main qu'une fois la sélection finie.
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&raw const class); // échec sans gravité si déjà enregistrée
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (width, height) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            CLASS,
            w!("36Wallpapers - zone"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(module.into()),
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 150, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while STATE.with(|s| s.borrow().done.is_none())
            && GetMessageW(&raw mut msg, None, 0, 0).as_bool()
        {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
        let _ = DestroyWindow(hwnd);

        let rect = STATE.with(|s| s.borrow_mut().done.take().flatten())?;
        // Coordonnées client → bureau virtuel.
        Some(PixelRect {
            x: rect.left + x,
            y: rect.top + y,
            width: u32::try_from(rect.right - rect.left).ok()?,
            height: u32::try_from(rect.bottom - rect.top).ok()?,
        })
    }
}

/// Rectangle normalisé entre deux points (quel que soit le sens du glissé).
fn normalized(a: POINT, b: POINT) -> RECT {
    RECT {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    }
}

/// Coordonnées signées de la souris dans lParam (équivalent de GET_X/Y_LPARAM).
fn mouse_point(lparam: LPARAM) -> POINT {
    #[allow(clippy::cast_possible_truncation)] // découpage voulu des 2 × 16 bits
    POINT {
        x: i32::from(lparam.0 as u16 as i16),
        y: i32::from((lparam.0 >> 16) as u16 as i16),
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let p = mouse_point(lparam);
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.start = Some(p);
                s.current = p;
            });
            // SAFETY: fenêtre de ce thread ; capture relâchée au bouton levé.
            unsafe { SetCapture(hwnd) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let dragging = STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.current = mouse_point(lparam);
                s.start.is_some()
            });
            if dragging {
                // SAFETY: fenêtre valide ; FALSE : le fond est entièrement repeint par WM_PAINT.
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: relâche la capture prise au bouton enfoncé.
            let _ = unsafe { ReleaseCapture() };
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                if let Some(start) = s.start {
                    let r = normalized(start, mouse_point(lparam));
                    let big_enough = r.right - r.left >= MIN_SIZE && r.bottom - r.top >= MIN_SIZE;
                    // Un simple clic ne valide rien : on recommence.
                    if big_enough {
                        s.done = Some(Some(r));
                    } else {
                        s.start = None;
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            STATE.with(|s| s.borrow_mut().done = Some(None));
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
            STATE.with(|s| s.borrow_mut().done = Some(None));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: séquence de peinture standard sur la fenêtre de ce thread ; tous les
            // objets GDI créés ici sont sélectionnés hors du DC puis supprimés.
            unsafe { paint(hwnd) };
            LRESULT(0)
        }
        // SAFETY: transmission standard.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Dessin en double tampon : fond sombre, zone plus claire bordée de blanc, consigne.
///
/// # Safety
/// `hwnd` doit être la fenêtre du calque, sur le thread qui l'a créée.
unsafe fn paint(hwnd: HWND) {
    // SAFETY: voir la documentation de la fonction.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &raw mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &raw mut client);
        let memory = CreateCompatibleDC(Some(hdc));
        let bitmap = CreateCompatibleBitmap(hdc, client.right, client.bottom);
        let previous = SelectObject(memory, bitmap.into());

        let background = CreateSolidBrush(COLORREF(0x0010_1010));
        let fill = CreateSolidBrush(COLORREF(0x0060_6060));
        let border = CreateSolidBrush(COLORREF(0x00FF_FFFF));
        FillRect(memory, &raw const client, background);
        let (start, current, mut hint) = STATE.with(|s| {
            let s = s.borrow();
            (s.start, s.current, s.hint.clone())
        });
        if let Some(start) = start {
            let r = normalized(start, current);
            FillRect(memory, &raw const r, fill);
            FrameRect(memory, &raw const r, border);
            let inner = RECT {
                left: r.left + 1,
                top: r.top + 1,
                right: r.right - 1,
                bottom: r.bottom - 1,
            };
            FrameRect(memory, &raw const inner, border);
            // Dimensions de la zone, en haut à gauche du rectangle.
            let mut size: Vec<u16> = format!("{} × {}", r.right - r.left, r.bottom - r.top)
                .encode_utf16()
                .collect();
            let mut label = RECT {
                left: r.left + 6,
                top: r.top + 4,
                right: r.right,
                bottom: r.top + 30,
            };
            SetBkMode(memory, TRANSPARENT);
            SetTextColor(memory, COLORREF(0x00FF_FFFF));
            DrawTextW(memory, &mut size, &raw mut label, DT_SINGLELINE);
        }
        SetBkMode(memory, TRANSPARENT);
        SetTextColor(memory, COLORREF(0x00FF_FFFF));
        let mut top = RECT {
            left: client.left,
            top: client.top + 24,
            right: client.right,
            bottom: client.top + 60,
        };
        DrawTextW(
            memory,
            &mut hint,
            &raw mut top,
            DT_CENTER | DT_TOP | DT_SINGLELINE,
        );

        let _ = BitBlt(
            hdc,
            0,
            0,
            client.right,
            client.bottom,
            Some(memory),
            0,
            0,
            SRCCOPY,
        );
        SelectObject(memory, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteObject(background.into());
        let _ = DeleteObject(fill.into());
        let _ = DeleteObject(border.into());
        let _ = DeleteDC(memory);
        let _ = EndPaint(hwnd, &raw const ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_is_normalized_whatever_the_drag_direction() {
        let r = normalized(POINT { x: 100, y: 50 }, POINT { x: 10, y: 80 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (10, 50, 100, 80));
    }

    #[test]
    fn mouse_coordinates_are_signed() {
        // x = -5 (0xFFFB), y = 300 : un écran à gauche du principal donne des x négatifs.
        let lparam = LPARAM((300 << 16) | 0xFFFB);
        let p = mouse_point(lparam);
        assert_eq!((p.x, p.y), (-5, 300));
    }
}
