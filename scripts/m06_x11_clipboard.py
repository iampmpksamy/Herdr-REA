#!/usr/bin/env python3
"""HERDR REA M06: an independent X11 CLIPBOARD reader/writer (libX11 through ctypes).

Used to check that the app's copy really reaches the X11 clipboard and that text another
program owns really pastes into the app, without the app reporting on itself.

    python3 scripts/m06_x11_clipboard.py read                 print CLIPBOARD as UTF-8
    python3 scripts/m06_x11_clipboard.py serve <text> <secs>  own CLIPBOARD and answer requests
"""
import ctypes
import ctypes.util
import sys
import time

x = ctypes.CDLL(ctypes.util.find_library('X11'))
Atom = Window = ctypes.c_ulong


class XSelectionEvent(ctypes.Structure):
    _fields_ = [('type', ctypes.c_int), ('serial', ctypes.c_ulong), ('send_event', ctypes.c_int),
                ('display', ctypes.c_void_p), ('requestor', Window), ('selection', Atom),
                ('target', Atom), ('property', Atom), ('time', ctypes.c_ulong)]


class XSelectionRequestEvent(ctypes.Structure):
    _fields_ = [('type', ctypes.c_int), ('serial', ctypes.c_ulong), ('send_event', ctypes.c_int),
                ('display', ctypes.c_void_p), ('owner', Window), ('requestor', Window),
                ('selection', Atom), ('target', Atom), ('property', Atom), ('time', ctypes.c_ulong)]


class XEvent(ctypes.Union):
    _fields_ = [('type', ctypes.c_int), ('xselection', XSelectionEvent),
                ('xselectionrequest', XSelectionRequestEvent), ('pad', ctypes.c_long * 24)]


x.XOpenDisplay.restype = ctypes.c_void_p
x.XOpenDisplay.argtypes = [ctypes.c_char_p]
x.XInternAtom.restype = Atom
x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x.XDefaultRootWindow.restype = Window
x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x.XCreateSimpleWindow.restype = Window
x.XCreateSimpleWindow.argtypes = [ctypes.c_void_p, Window] + [ctypes.c_int] * 2 + [ctypes.c_uint] * 3 + [ctypes.c_ulong] * 2
x.XConvertSelection.argtypes = [ctypes.c_void_p, Atom, Atom, Atom, Window, ctypes.c_ulong]
x.XSetSelectionOwner.argtypes = [ctypes.c_void_p, Atom, Window, ctypes.c_ulong]
x.XGetSelectionOwner.restype = Window
x.XGetSelectionOwner.argtypes = [ctypes.c_void_p, Atom]
x.XPending.argtypes = [ctypes.c_void_p]
x.XNextEvent.argtypes = [ctypes.c_void_p, ctypes.POINTER(XEvent)]
x.XFlush.argtypes = [ctypes.c_void_p]
x.XSendEvent.argtypes = [ctypes.c_void_p, Window, ctypes.c_int, ctypes.c_long, ctypes.POINTER(XEvent)]
x.XChangeProperty.argtypes = [ctypes.c_void_p, Window, Atom, Atom, ctypes.c_int, ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
x.XGetWindowProperty.argtypes = [ctypes.c_void_p, Window, Atom, ctypes.c_long, ctypes.c_long, ctypes.c_int, Atom,
                                 ctypes.POINTER(Atom), ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_ulong),
                                 ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_void_p)]
x.XFree.argtypes = [ctypes.c_void_p]

SelectionNotify, SelectionRequest = 31, 30
d = x.XOpenDisplay(None)
if not d:
    sys.exit('cannot open DISPLAY')
atom = lambda name: x.XInternAtom(d, name.encode(), 0)
CLIPBOARD, UTF8, TARGETS, PROP = atom('CLIPBOARD'), atom('UTF8_STRING'), atom('TARGETS'), atom('REA_M06_CLIP')
win = x.XCreateSimpleWindow(d, x.XDefaultRootWindow(d), 0, 0, 1, 1, 0, 0, 0)


def read(timeout=5.0):
    x.XConvertSelection(d, CLIPBOARD, UTF8, PROP, win, 0)
    x.XFlush(d)
    ev, end = XEvent(), time.time() + timeout
    while time.time() < end:
        while x.XPending(d):
            x.XNextEvent(d, ctypes.byref(ev))
            if ev.type == SelectionNotify:
                if ev.xselection.property == 0:
                    return None
                t, f, n, rest, data = Atom(), ctypes.c_int(), ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_void_p()
                x.XGetWindowProperty(d, win, PROP, 0, 1 << 24, 1, 0, ctypes.byref(t), ctypes.byref(f),
                                     ctypes.byref(n), ctypes.byref(rest), ctypes.byref(data))
                text = ctypes.string_at(data, n.value).decode('utf-8', 'replace') if data else ''
                x.XFree(data)
                return text
        time.sleep(0.02)
    return None


def serve(text, seconds):
    data = text.encode()
    x.XSetSelectionOwner(d, CLIPBOARD, win, 0)
    x.XFlush(d)
    if x.XGetSelectionOwner(d, CLIPBOARD) != win:
        sys.exit('could not own CLIPBOARD')
    print('serving', flush=True)
    ev, end = XEvent(), time.time() + seconds
    while time.time() < end:
        while x.XPending(d):
            x.XNextEvent(d, ctypes.byref(ev))
            if ev.type != SelectionRequest:
                continue
            r = ev.xselectionrequest
            reply = XEvent()
            reply.xselection.type, reply.xselection.requestor = SelectionNotify, r.requestor
            reply.xselection.selection, reply.xselection.target = r.selection, r.target
            reply.xselection.time, reply.xselection.property = r.time, r.property
            if r.target == TARGETS:
                targets = (Atom * 2)(TARGETS, UTF8)
                x.XChangeProperty(d, r.requestor, r.property, atom('ATOM'), 32, 0, ctypes.cast(targets, ctypes.c_char_p), 2)
            elif r.target in (UTF8, atom('STRING'), atom('TEXT'), atom('text/plain;charset=utf-8')):
                x.XChangeProperty(d, r.requestor, r.property, r.target, 8, 0, data, len(data))
            else:
                reply.xselection.property = 0
            x.XSendEvent(d, r.requestor, 0, 0, ctypes.byref(reply))
            x.XFlush(d)
        time.sleep(0.02)


if __name__ == '__main__':
    if sys.argv[1:2] == ['read']:
        value = read()
        if value is None:
            sys.exit('CLIPBOARD empty or not answered')
        sys.stdout.write(value)
    elif sys.argv[1:2] == ['serve']:
        serve(sys.argv[2], float(sys.argv[3]))
    else:
        sys.exit(__doc__)
