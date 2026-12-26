"""Hardware test: restart and simulate a Windows resume with a remembered phone.

Run with the GUI closed. Does not change pairing, radio state or phone settings.
"""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import time

user = c.windll.user32
user.SetProcessDPIAware()
user.FindWindowW.restype = w.HWND
user.GetWindow.restype = w.HWND
user.GetDC.restype = w.HDC
gdi = c.windll.gdi32
gdi.CreateCompatibleDC.restype = w.HDC
gdi.CreateCompatibleBitmap.restype = w.HBITMAP
gdi.SelectObject.restype = w.HANDLE
exe = Path('dist/PulseBridge.exe').resolve()
setting = Path(os.environ['LOCALAPPDATA']) / 'PulseBridge' / 'last-device.txt'


def main_window():
    return w.HWND(user.FindWindowW('PulseBridge.Window.1', 'PulseBridge'))


def details(main):
    user.PostMessageW(main, 0x111, 8, 0)
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        panel = w.HWND(user.FindWindowW('PulseBridge.Diagnostics.1', 'PulseBridge · 运行监控与诊断'))
        if panel and user.IsWindowVisible(panel):
            break
        time.sleep(.025)
    else:
        raise AssertionError('Details did not open')
    assert user.GetWindowThreadProcessId(panel, None) == user.GetWindowThreadProcessId(main, None)
    rect = w.RECT()
    assert user.GetClientRect(panel, c.byref(rect))
    scale = min(user.GetDpiForWindow(panel)/96, rect.right/820, rect.bottom/526)
    def click(x, y, modal=False):
        user.UpdateWindow(panel)
        point = round(x*scale) + (round(y*scale) << 16)
        user.SendMessageW(panel, 0x201, 1, point)
        (user.PostMessageW if modal else user.SendMessageW)(panel, 0x202, 0, point)

    click(70, 92)  # Bluetooth page
    click(rect.right/scale-100, 88, modal=True)
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        dlg = w.HWND(user.FindWindowW('#32770', '蓝牙技术信息 · 仅供本机查看'))
        if dlg and user.GetWindow(dlg, 4) == panel.value:
            break
        time.sleep(.025)
    else:
        raise AssertionError('Technical information did not open')
    text = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def child(handle, _):
        data = c.create_unicode_buffer(2048)
        user.SendMessageW(w.HWND(handle), 13, len(data), data)
        text.append(data.value)
        return 1

    user.EnumChildWindows(dlg, child, 0)
    user.PostMessageW(dlg, 0x10, 0, 0)
    deadline = time.monotonic() + 2
    while user.IsWindowVisible(dlg) and time.monotonic() < deadline:
        time.sleep(.01)
    assert not user.IsWindowVisible(dlg)
    user.SendMessageW(panel, 0x10, 0, 0)
    return next((s for s in text if s.startswith('已连接')), '')


def indicator(main):
    # Wait for DWM to present the frame after a resume or reconnect command.
    # PrintWindow handles the cross-process device context transfer.
    scale = user.GetDpiForWindow(main) / 96
    src = w.HDC(user.GetDC(main))
    dc = w.HDC(gdi.CreateCompatibleDC(src))
    rect=w.RECT()
    assert user.GetClientRect(main,c.byref(rect))
    bitmap = w.HBITMAP(gdi.CreateCompatibleBitmap(src, rect.right, rect.bottom))
    old = w.HANDLE(gdi.SelectObject(dc, bitmap))
    try:
        c.windll.dwmapi.DwmFlush()
        assert user.PrintWindow(main, dc, 3)
        return gdi.GetPixel(dc, round(342*scale), round(28*scale))
    finally:
        gdi.SelectObject(dc, old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(dc)
        user.ReleaseDC(main, src)


def verify(main, label, started):
    while time.monotonic() - started < 50:
        user.UpdateWindow(main)
        if indicator(main) == 0x5f8707:  # connected indicator, COLORREF
            break
        time.sleep(.015)
    else:
        raise AssertionError(f'{label}: connected indicator not observed')
    elapsed = time.monotonic() - started
    first = details(main)
    assert first.startswith('已连接'), label
    assert '正在启用通知' in first or '通知已就绪' in first, label
    pending = '正在启用通知' in first
    state = first
    while '通知已就绪' not in state and time.monotonic()-started < 40:
        time.sleep(.25)
        state = details(main)
        assert state.startswith('已连接'), f'{label}: lost connected state during setup'
    assert '通知已就绪' in state and 'MTU' in state and 'CI ' in state
    assert setting.read_bytes() == remembered
    print(f'PASS: {label}, rendered connected at {elapsed:.3f}s, shown before subscription={pending}, same saved phone, DS+NS ready')
    return pending


if __name__ == '__main__':
    assert not main_window(), 'Exit PulseBridge before testing'
    remembered = setting.read_bytes()
    assert remembered, 'Connect a phone once before testing'
    observed_early = False
    for attempt in range(2):
        started = time.monotonic()
        app = subprocess.Popen([str(exe)])
        try:
            assert user.WaitForInputIdle(w.HANDLE(app._handle), 6000) == 0
            main = main_window()
            while (not main or not user.IsWindowVisible(main)) and time.monotonic()-started < 5:
                time.sleep(.01)
                main=main_window()
            pid = w.DWORD()
            user.GetWindowThreadProcessId(main, c.byref(pid))
            assert pid.value == app.pid
            observed_early |= verify(main, f'launch {attempt + 1}', started)
            if attempt == 1:
                started = time.monotonic()
                user.SendMessageW(main, 0x218, 0x12, 0)  # PBT_APMRESUMEAUTOMATIC
                verify(main, 'simulated resume', started)
                started = time.monotonic()
                for _ in range(3):
                    user.SendMessageW(main, 0x111, 2, 0)
                verify(main, 'three rapid retries', started)
        finally:
            if app.poll() is None:
                pid = w.DWORD()
                main = main_window()
                user.GetWindowThreadProcessId(main, c.byref(pid))
                if pid.value == app.pid:
                    user.SendMessageW(main, 0x111, 7, 0)
        assert app.wait(timeout=5) == 0
    assert observed_early, 'Did not observe the connected state before subscription'
