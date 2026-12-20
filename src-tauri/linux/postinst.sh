#!/bin/sh
# After installing the .deb: the controller rule also counts for one that's plugged in already.
udevadm control --reload-rules 2>/dev/null || true
udevadm trigger --action=change --subsystem-match=hidraw 2>/dev/null || true
