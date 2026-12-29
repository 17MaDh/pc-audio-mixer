package com.pcaudiomixer.ui.mixer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import coil3.compose.SubcomposeAsyncImage
import coil3.network.NetworkHeaders
import coil3.network.httpHeaders
import coil3.request.ImageRequest
import com.pcaudiomixer.MixerViewModel
import com.pcaudiomixer.R
import com.pcaudiomixer.data.App
import com.pcaudiomixer.data.Device
import com.pcaudiomixer.data.Mixer
import com.pcaudiomixer.data.SYSTEM_SOUNDS_ID
import com.pcaudiomixer.data.Target
import com.pcaudiomixer.net.PairedPc
import com.pcaudiomixer.net.Status

@Composable
fun MixerScreen(
    model: MixerViewModel,
    pc: PairedPc,
    status: Status,
    dimmed: Boolean,
    onSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val mixer = model.mixer
    val online = status == Status.Online
    Column(modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 8.dp)) {
        TopBar(mixer?.serverName ?: pc.name, status, onSettings) {
            MediaBar(model, pc, online, dimmed, Modifier.widthIn(max = 520.dp))
        }
        when {
            status == Status.Incompatible -> Notice(stringResource(R.string.incompatible))
            mixer == null -> Notice(stringResource(R.string.connecting_to, pc.name), stringResource(R.string.connecting_help))
            // Offline, the last known state stays readable but locked.
            else -> Row(
                Modifier.fillMaxSize().alpha(if (online) 1f else 0.4f),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                MasterStrip(model, mixer, online, dimmed)
                LazyRow(Modifier.weight(1f).fillMaxHeight(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (mixer.apps.isEmpty()) {
                        item("no-apps") {
                            Box(Modifier.fillParentMaxSize(0.6f)) { Notice(stringResource(R.string.no_apps)) }
                        }
                    }
                    items(mixer.apps, key = { it.id }) { app ->
                        AppStrip(model, mixer, app, pc, online, dimmed, Modifier.animateItem())
                    }
                    if (mixer.inputs.isNotEmpty()) {
                        item("microphone") { MicStrip(model, mixer, online, dimmed) }
                    }
                }
            }
        }
    }
}

@Composable
private fun TopBar(name: String, status: Status, onSettings: () -> Unit, media: @Composable () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val online = status == Status.Online
    Row(
        Modifier.fillMaxWidth().padding(bottom = 8.dp).height(56.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(name, style = MaterialTheme.typography.titleMedium)
        if (status != Status.Incompatible) {
            Surface(Modifier.size(8.dp), CircleShape, color = if (online) colors.outline else colors.primary) {}
            Text(
                stringResource(if (online) R.string.online else R.string.reconnecting),
                style = MaterialTheme.typography.bodyMedium,
                color = if (online) colors.onSurfaceVariant else colors.primary,
            )
        }
        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { media() }
        IconButton(onSettings) {
            Icon(painterResource(R.drawable.ic_settings), stringResource(R.string.settings), tint = colors.onSurfaceVariant)
        }
    }
}

@Composable
private fun Notice(text: String, detail: String? = null) {
    Column(
        Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        if (detail != null) {
            Text(detail, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun MasterStrip(model: MixerViewModel, mixer: Mixer, online: Boolean, dimmed: Boolean) {
    val peak = remember(model) { model.peaks.level(Target.Master) }
    Strip(
        name = stringResource(R.string.master),
        level = mixer.master,
        volume = { model.volume(Target.Master, mixer.master?.volume ?: 0f) },
        peak = { peak.floatValue },
        enabled = online,
        dimmed = dimmed,
        actions = model.actions(Target.Master),
        picture = { StripIcon(R.drawable.ic_volume) },
        device = {
            DefaultPicker(
                mixer.outputs, mixer.defaults.output, stringResource(R.string.no_output),
                stringResource(R.string.choose_default_output), online, dimmed, model::setDefault,
            )
            val output = mixer.outputs.find { it.id == mixer.defaults.output }
            if (output != null && hasRoomForExtras()) SpatialPicker(model, output, online, dimmed)
        },
        width = 168.dp,
    )
}

@Composable
private fun MicStrip(model: MixerViewModel, mixer: Mixer, online: Boolean, dimmed: Boolean) {
    val peak = remember(model) { model.peaks.level(Target.Mic) }
    Strip(
        name = stringResource(R.string.microphone),
        level = mixer.mic,
        volume = { model.volume(Target.Mic, mixer.mic?.volume ?: 0f) },
        peak = { peak.floatValue },
        enabled = online,
        dimmed = dimmed,
        actions = model.actions(Target.Mic),
        picture = { StripIcon(R.drawable.ic_mic) },
        device = {
            DefaultPicker(
                mixer.inputs, mixer.defaults.input, stringResource(R.string.no_input),
                stringResource(R.string.choose_default_input), online, dimmed, model::setDefault,
            )
        },
    )
}

@Composable
private fun AppStrip(
    model: MixerViewModel,
    mixer: Mixer,
    app: App,
    pc: PairedPc,
    online: Boolean,
    dimmed: Boolean,
    modifier: Modifier,
) {
    val target = remember(app.id) { Target.AppStrip(app.id) }
    val peak = remember(model, target) { model.peaks.level(target) }
    Strip(
        name = app.name,
        level = app.level,
        volume = { model.volume(target, app.volume) },
        // Windows measures an app before its own volume is applied.
        peak = { if (app.muted) 0f else peak.floatValue * model.volume(target, app.volume) },
        enabled = online,
        dimmed = dimmed,
        actions = model.actions(target),
        picture = { AppIcon(app, pc) },
        // System sounds have no window to show.
        onOpen = { model.showOnPc(app) }.takeIf { mixer.showApps && app.id != SYSTEM_SOUNDS_ID },
        device = {
            if (app.id == SYSTEM_SOUNDS_ID) Spacer(Modifier.height(48.dp)) else RoutePicker(model, mixer, app, online, dimmed)
        },
        modifier = modifier,
    )
}

@Composable
private fun RoutePicker(model: MixerViewModel, mixer: Mixer, app: App, online: Boolean, dimmed: Boolean) {
    val outputs = mixer.outputs
    val default = outputs.find { it.id == mixer.defaults.output }?.name ?: stringResource(R.string.no_output)
    val unplugged = stringResource(R.string.not_connected)
    val route = app.route
    val shown = when (route) {
        null -> stringResource(R.string.follows_default)
        else -> outputs.find { it.id == route }?.name ?: unplugged
    }
    Picker(
        shown = shown,
        description = stringResource(R.string.choose_output, app.name),
        choices = listOf(Choice(null, stringResource(R.string.follow_default_now, default))) +
            outputs.map { Choice(it.id, it.name) },
        selected = route,
        enabled = online,
        dimmed = dimmed,
        onChoose = { id -> model.route(app, outputs.find { it.id == id }) },
        highlighted = route != null,
    )
}

@Composable
private fun SpatialPicker(model: MixerViewModel, output: Device, online: Boolean, dimmed: Boolean) {
    val spatial = output.spatial ?: return
    Picker(
        shown = when (val format = spatial.format) {
            null -> stringResource(R.string.spatial_off)
            else -> spatial.formats.find { it.id == format }?.name ?: stringResource(R.string.spatial_other)
        },
        description = stringResource(R.string.choose_spatial),
        choices = listOf(Choice(null, stringResource(R.string.off))) + spatial.formats.map { Choice(it.id, it.name) },
        selected = spatial.format,
        enabled = online,
        dimmed = dimmed,
        onChoose = { model.setSpatial(output, it) },
        highlighted = spatial.format != null,
    )
}

@Composable
private fun DefaultPicker(
    devices: List<Device>,
    current: String?,
    none: String,
    description: String,
    online: Boolean,
    dimmed: Boolean,
    onChoose: (Device) -> Unit,
) = Picker(
    shown = devices.find { it.id == current }?.name ?: none,
    description = description,
    choices = devices.map { Choice(it.id, it.name) },
    selected = current,
    enabled = online && devices.isNotEmpty(),
    dimmed = dimmed,
    onChoose = { id -> devices.find { it.id == id }?.let(onChoose) },
)

private fun MixerViewModel.actions(target: Target) = StripActions(
    onMove = { moveFader(target, it) },
    onSet = { setVolume(target, it) },
    onMute = { setMuted(target, it) },
)

@Composable
private fun StripIcon(icon: Int) {
    Icon(painterResource(icon), null, Modifier.size(32.dp), tint = MaterialTheme.colorScheme.primary)
}

@Composable
private fun AppIcon(app: App, pc: PairedPc) {
    val rev = app.iconRev
    if (rev == null) return LetterTile(app.name)
    SubcomposeAsyncImage(
        rememberPcImage(pc, pc.iconUrl(app.id, rev)),
        null,
        Modifier.size(40.dp),
        error = { LetterTile(app.name) },
    )
}

/** A picture that the PC gives only to paired tablets. */
@Composable
fun rememberPcImage(pc: PairedPc, url: String): ImageRequest {
    val context = LocalContext.current
    return remember(pc.token, url) {
        ImageRequest.Builder(context)
            .data(url)
            .httpHeaders(NetworkHeaders.Builder().set("Authorization", "Bearer ${pc.token}").build())
            .build()
    }
}

@Composable
private fun LetterTile(name: String) {
    Surface(
        Modifier.size(40.dp),
        shape = RoundedCornerShape(10.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(name.take(1).uppercase(), style = MaterialTheme.typography.titleMedium)
        }
    }
}
