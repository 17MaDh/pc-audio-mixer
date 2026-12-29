package com.pcaudiomixer.ui.mixer

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.pcaudiomixer.R
import com.pcaudiomixer.data.Level
import com.pcaudiomixer.ui.theme.LocalMixerColors
import kotlin.math.roundToInt

private val ControlShape = RoundedCornerShape(10.dp)

/** Below this window height, the fader needs the space more than extras do. */
private val ROOM_FOR_EXTRAS = 440.dp

/** What a strip's fader and mute button do. */
class StripActions(
    val onMove: (Float) -> Unit,
    val onSet: (Float) -> Unit,
    val onMute: (Boolean) -> Unit,
)

/** Whether the device pickers sit above the pictures instead of at the bottom. */
val LocalDevicesOnTop = staticCompositionLocalOf { false }

data class Choice(val id: String?, val label: String)

@Composable
fun hasRoomForExtras() = LocalWindowInfo.current.containerDpSize.height >= ROOM_FOR_EXTRAS

/**
 * One channel: picture, name, value, fader with meter, mute and device.
 * A null [level] means there is no device to control.
 * Tapping the picture or name runs [onOpen], if there is one.
 */
@Composable
fun Strip(
    name: String,
    level: Level?,
    volume: () -> Float,
    peak: () -> Float,
    enabled: Boolean,
    dimmed: Boolean,
    actions: StripActions,
    picture: @Composable () -> Unit,
    device: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    onOpen: (() -> Unit)? = null,
    width: Dp = 120.dp,
) {
    val usable = enabled && level != null
    val muted = level?.muted == true
    val devicesOnTop = LocalDevicesOnTop.current
    var editing by remember { mutableStateOf(false) }
    // Dialogs sit above the dimming, so they cannot stay open under it.
    LaunchedEffect(dimmed, usable) { if (dimmed || !usable) editing = false }

    Surface(
        modifier.width(width).fillMaxHeight(),
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surface,
        border = BorderStroke(1.dp, LocalMixerColors.current.stripBorder),
    ) {
        Column(
            Modifier.padding(horizontal = 8.dp, vertical = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (devicesOnTop) device()
            Header(name, picture, onOpen, enabled)
            if (level != null) VolumeText(volume, muted) else Text("–", style = MaterialTheme.typography.titleLarge)
            val meter = rememberMeter(peak)
            Fader(
                volume = { if (level == null) 0f else volume() },
                meter = { meter.floatValue },
                label = stringResource(R.string.volume_of, name),
                muted = muted || level == null,
                enabled = usable,
                onMove = actions.onMove,
                onRelease = actions.onSet,
                onEdit = { editing = true },
                modifier = Modifier.weight(1f).fillMaxWidth(),
            )
            MuteButton(name, muted, usable, actions.onMute)
            if (!devicesOnTop) device()
        }
    }
    if (editing) {
        VolumeDialog(name, volume(), onDismiss = { editing = false }) {
            editing = false
            actions.onSet(it)
        }
    }
}

@Composable
private fun Header(name: String, picture: @Composable () -> Unit, onOpen: (() -> Unit)?, enabled: Boolean) {
    val open = if (onOpen == null) Modifier else Modifier
        .clip(ControlShape)
        .clickable(enabled, stringResource(R.string.show_on_pc), Role.Button, onClick = onOpen)
    Column(
        Modifier.fillMaxWidth().then(open),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (hasRoomForExtras()) {
            Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) { picture() }
        }
        Text(
            name,
            style = MaterialTheme.typography.labelLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

// On its own, so a moving fader rebuilds this text and nothing around it.
@Composable
private fun VolumeText(volume: () -> Float, muted: Boolean) {
    Text(
        stringResource(R.string.percent, (volume() * 100).roundToInt()),
        style = MaterialTheme.typography.titleLarge,
        color = if (muted) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
    )
}

@Composable
private fun MuteButton(name: String, muted: Boolean, enabled: Boolean, onMute: (Boolean) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val description = stringResource(R.string.mute_named, name)
    Surface(
        Modifier
            .fillMaxWidth()
            .height(48.dp)
            .toggleable(muted, enabled = enabled, role = Role.Switch, onValueChange = onMute)
            .semantics { contentDescription = description },
        shape = ControlShape,
        color = if (muted) colors.error else colors.surfaceContainerHighest,
        contentColor = if (muted) colors.onError else colors.onSurface,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(painterResource(if (muted) R.drawable.ic_volume_off else R.drawable.ic_volume), null)
        }
    }
}

/** Shows the current choice and opens the list of others. */
@Composable
fun Picker(
    shown: String,
    description: String,
    choices: List<Choice>,
    selected: String?,
    enabled: Boolean,
    dimmed: Boolean,
    onChoose: (String?) -> Unit,
    highlighted: Boolean = false,
) {
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(dimmed, enabled) { if (dimmed || !enabled) open = false }
    val colors = MaterialTheme.colorScheme
    Box(Modifier.fillMaxWidth()) {
        Surface(
            onClick = { open = true },
            modifier = Modifier.fillMaxWidth().height(48.dp).semantics { contentDescription = "$description: $shown" },
            enabled = enabled,
            shape = ControlShape,
            color = if (highlighted) colors.secondaryContainer else colors.surfaceContainer,
            contentColor = if (highlighted) colors.onSecondaryContainer else colors.onSurfaceVariant,
        ) {
            Row(Modifier.padding(start = 8.dp, end = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    shown,
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Icon(painterResource(R.drawable.ic_expand), null, Modifier.size(20.dp))
            }
        }
        DropdownMenu(
            open,
            onDismissRequest = { open = false },
            containerColor = colors.surfaceContainerHighest,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.5f)),
        ) {
            choices.forEach { choice ->
                DropdownMenuItem(
                    text = { Text(choice.label) },
                    onClick = {
                        open = false
                        if (choice.id != selected) onChoose(choice.id)
                    },
                    leadingIcon = {
                        if (choice.id == selected) Icon(painterResource(R.drawable.ic_check), null)
                    },
                )
            }
        }
    }
}

@Composable
private fun VolumeDialog(name: String, volume: Float, onDismiss: () -> Unit, onSet: (Float) -> Unit) {
    val start = (volume * 100).roundToInt().toString()
    var text by remember { mutableStateOf(TextFieldValue(start, TextRange(0, start.length))) }
    val typed = text.text.toIntOrNull()?.takeIf { it in 0..100 }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    fun done() {
        if (typed != null) onSet(typed / 100f)
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.set_volume_of, name)) },
        text = {
            OutlinedTextField(
                text,
                onValueChange = { new -> if (new.text.length <= 3 && new.text.all { it in '0'..'9' }) text = new },
                Modifier.focusRequester(focus),
                label = { Text(stringResource(R.string.volume_field)) },
                singleLine = true,
                isError = typed == null && text.text.isNotEmpty(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { done() }),
            )
        },
        confirmButton = {
            TextButton(onClick = ::done, enabled = typed != null) { Text(stringResource(R.string.set)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
