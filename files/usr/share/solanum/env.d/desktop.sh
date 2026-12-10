XDG_CURRENT_DESKTOP=sway
XDG_SESSION_DESKTOP=sway
XDG_SESSION_TYPE=wayland
XCURSOR_THEME=Bibata-Modern-Ice
XCURSOR_SIZE=24
GDK_BACKEND="wayland,x11,*"
QT_QPA_PLATFORM="wayland;xcb"
QT_WAYLAND_DISABLE_WINDOWDECORATION=1
MOZ_ENABLE_WAYLAND=1
ELECTRON_OZONE_PLATFORM_HINT=wayland
OZONE_PLATFORM=wayland
_JAVA_AWT_WM_NONREPARENTING=1
if [ -r /etc/default/keyboard ]; then
  . /etc/default/keyboard
  case ${XKBLAYOUT%%,*} in
    af | am | ara | bd | bg | bt | by | et | ge | gn | gr | il | in | iq | ir | kg | kh | kz | la | lk | ma | mk | mm | mn | mv | my | np | pk | rs | ru | sy | th | tj | ua | uz)
      XKBLAYOUT="us,$XKBLAYOUT"
      XKBVARIANT=",$XKBVARIANT"
      case $XKBOPTIONS in
        *grp:*) ;;
        *) XKBOPTIONS="${XKBOPTIONS:+$XKBOPTIONS,}grp:alt_shift_toggle" ;;
      esac
      ;;
  esac
  [ -z "$XKBMODEL" ] || XKB_DEFAULT_MODEL=$XKBMODEL
  [ -z "$XKBLAYOUT" ] || XKB_DEFAULT_LAYOUT=$XKBLAYOUT
  [ -z "$XKBVARIANT" ] || XKB_DEFAULT_VARIANT=$XKBVARIANT
  [ -z "$XKBOPTIONS" ] || XKB_DEFAULT_OPTIONS=$XKBOPTIONS
  unset XKBMODEL XKBLAYOUT XKBVARIANT XKBOPTIONS BACKSPACE
fi
