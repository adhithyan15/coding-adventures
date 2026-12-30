// HostButton is used directly, without a toolkit wrapper or style part.
// The dynamic label keeps the native and branded cases on one data contract.
layout NativeDefaultButton {
  HostButton [ native-default-button ] (
    label : slot: label ,
    disabled : slot: disabled ,
    onClick : emit: onClick
  )
}
