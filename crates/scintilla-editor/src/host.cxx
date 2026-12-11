#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commctrl.h>
#include <cstdint>
#include <deque>
#include <mutex>
#include <new>
#include <string>
#include <string_view>
#include "ILexer.h"
#include "Scintilla.h"
#include "LexerModule.h"

extern const Lexilla::LexerModule lmSQL;
extern "C" int Scintilla_RegisterClasses(void *instance);

struct NativeEvent {
    uint32_t kind;
    intptr_t position;
};

struct Host {
    HWND window = nullptr;
    HWND editor = nullptr;
    void (*wake)(void *) = nullptr;
    void *user = nullptr;
    uint64_t revision = 0;
    std::deque<NativeEvent> events;

    void notify(uint32_t kind, intptr_t position = 0) {
        events.push_back({kind, position});
        if (wake) wake(user);
    }
};

static LRESULT CALLBACK EditorProc(HWND window, UINT message, WPARAM w, LPARAM l,
                                   UINT_PTR, DWORD_PTR data) {
    auto *host = reinterpret_cast<Host *>(data);
    if (message == WM_KEYDOWN) {
        const bool control = (GetKeyState(VK_CONTROL) & 0x8000) != 0;
        if (w == VK_ESCAPE) host->notify(5);
        if (w == VK_F5) {
            host->notify(3);
            return 0;
        }
        if ((control && w == VK_SPACE) || (control && w == VK_OEM_PERIOD)) {
            host->notify(w == VK_SPACE ? 1 : 2,
                         SendMessageW(window, SCI_GETCURRENTPOS, 0, 0));
            return 0;
        }
    }
    return DefSubclassProc(window, message, w, l);
}

static LRESULT CALLBACK HostProc(HWND window, UINT message, WPARAM w, LPARAM l) {
    auto *host = reinterpret_cast<Host *>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (message == WM_NCCREATE) {
        host = static_cast<Host *>(reinterpret_cast<CREATESTRUCTW *>(l)->lpCreateParams);
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(host));
    }
    if (host) {
        if (message == WM_SIZE && host->editor) {
            MoveWindow(host->editor, 0, 0, LOWORD(l), HIWORD(l), TRUE);
        } else if (message == WM_NOTIFY) {
            const auto *event = reinterpret_cast<const SCNotification *>(l);
            if (event->nmhdr.hwndFrom == host->editor) {
                if (event->nmhdr.code == SCN_MODIFIED &&
                    (event->modificationType & (SC_MOD_INSERTTEXT | SC_MOD_DELETETEXT))) {
                    ++host->revision;
                    if (host->wake) host->wake(host->user);
                } else if (event->nmhdr.code == SCN_CHARADDED) {
                    host->notify(1, SendMessageW(host->editor, SCI_GETCURRENTPOS, 0, 0));
                } else if (event->nmhdr.code == SCN_MARGINCLICK && event->margin == 1) {
                    host->notify(2, event->position);
                } else if (event->nmhdr.code == SCN_DWELLSTART && event->position >= 0) {
                    host->notify(4, event->position);
                } else if (event->nmhdr.code == SCN_DWELLEND) {
                    SendMessageW(host->editor, SCI_CALLTIPCANCEL, 0, 0);
                }
            }
        } else if (message == WM_NCDESTROY) {
            host->window = nullptr;
            host->editor = nullptr;
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        }
    }
    return DefWindowProcW(window, message, w, l);
}

extern "C" Host *er_editor_create(HWND parent, void (*wake)(void *), void *user) {
    static std::once_flag registered;
    static bool ready = false;
    const auto instance = GetModuleHandleW(nullptr);
    std::call_once(registered, [=] {
        WNDCLASSW cls{};
        cls.lpfnWndProc = HostProc;
        cls.hInstance = instance;
        cls.lpszClassName = L"ER_SQL_EDITOR_HOST";
        ready = Scintilla_RegisterClasses(instance) != 0 && RegisterClassW(&cls) != 0;
    });
    if (!ready) return nullptr;
    auto *host = new (std::nothrow) Host;
    if (!host) { SetLastError(ERROR_NOT_ENOUGH_MEMORY); return nullptr; }
    host->wake = wake;
    host->user = user;
    host->window = CreateWindowExW(0, L"ER_SQL_EDITOR_HOST", L"",
        WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 0, 0, parent, nullptr, instance, host);
    if (host->window) {
        host->editor = CreateWindowExW(0, L"Scintilla", L"",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            0, 0, 0, 0, host->window, nullptr, instance, nullptr);
    }
    if (!host->editor || !SetWindowSubclass(host->editor, EditorProc, 1, reinterpret_cast<DWORD_PTR>(host))) {
        const auto error = GetLastError();
        if (host->window) DestroyWindow(host->window);
        delete host;
        SetLastError(error);
        return nullptr;
    }
    SendMessageW(host->editor, SCI_SETILEXER, 0, reinterpret_cast<LPARAM>(lmSQL.Create()));
    return host;
}

extern "C" void er_editor_destroy(Host *host) {
    host->wake = nullptr;
    if (host->window) DestroyWindow(host->window);
    delete host;
}

extern "C" bool er_editor_alive(const Host *host) { return host->editor != nullptr; }
extern "C" HWND er_editor_window(const Host *host) { return host->editor; }
extern "C" intptr_t er_editor_send(Host *host, uint32_t message, uintptr_t w, intptr_t l) {
    return SendMessageW(host->editor, message, w, l);
}
extern "C" uint64_t er_editor_revision(const Host *host) { return host->revision; }
extern "C" bool er_editor_event(Host *host, NativeEvent *event) {
    if (host->events.empty()) return false;
    *event = host->events.front();
    host->events.pop_front();
    return true;
}
extern "C" bool er_editor_layout(Host *host, int x, int y, int width, int height) {
    if (!host->window) { SetLastError(ERROR_INVALID_WINDOW_HANDLE); return false; }
    return SetWindowPos(host->window, nullptr, x, y, width, height,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW) != FALSE;
}
extern "C" void er_editor_hide(Host *host) {
    if (host->editor) {
        SendMessageW(host->editor, SCI_AUTOCCANCEL, 0, 0);
        SendMessageW(host->editor, SCI_CALLTIPCANCEL, 0, 0);
    }
    if (host->window) ShowWindow(host->window, SW_HIDE);
}
extern "C" int er_editor_popup(Host *host, const char *const *items, size_t count) {
    HMENU menu = CreatePopupMenu();
    if (!menu) return -2;
    for (size_t i = 0; i < count; ++i) {
        const int length = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, items[i], -1, nullptr, 0);
        std::wstring text(length, L'\0');
        if (!length || !MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, items[i], -1, text.data(), length) ||
            !AppendMenuW(menu, MF_STRING, i + 1, text.c_str())) {
            DestroyMenu(menu);
            return -2;
        }
    }
    POINT cursor{};
    if (!GetCursorPos(&cursor)) { DestroyMenu(menu); return -2; }
    SetFocus(host->editor);
    const int chosen = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                      cursor.x, cursor.y, host->window, nullptr);
    DestroyMenu(menu);
    return chosen - 1;
}
