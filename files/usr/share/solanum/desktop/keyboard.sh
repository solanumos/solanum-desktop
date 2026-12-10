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
