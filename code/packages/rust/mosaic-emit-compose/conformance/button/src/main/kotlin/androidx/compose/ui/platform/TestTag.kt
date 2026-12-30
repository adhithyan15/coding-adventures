package androidx.compose.ui.platform

import androidx.compose.ui.Modifier

fun Modifier.testTag(value: String): Modifier = copy(identifier = value)
