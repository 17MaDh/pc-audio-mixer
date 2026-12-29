package com.pcaudiomixer.ui.mixer

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import coil3.compose.SubcomposeAsyncImage
import com.pcaudiomixer.MixerViewModel
import com.pcaudiomixer.R
import com.pcaudiomixer.data.MediaAction
import com.pcaudiomixer.data.Player
import com.pcaudiomixer.net.PairedPc
import com.pcaudiomixer.ui.theme.LocalMixerColors

/** What is playing on the PC, with its buttons. */
@Composable
fun MediaBar(model: MixerViewModel, pc: PairedPc, enabled: Boolean, dimmed: Boolean, modifier: Modifier = Modifier) {
    val player = model.player ?: return
    Surface(
        modifier.height(56.dp),
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surface,
        border = BorderStroke(1.dp, LocalMixerColors.current.stripBorder),
    ) {
        Row(Modifier.padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            PlayerPicker(model, player, pc, enabled, dimmed, Modifier.weight(1f))
            // Media buttons point the same way in every language.
            CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                IconButton({ model.media(player, MediaAction.Previous) }, enabled = enabled && player.canPrevious) {
                    Icon(painterResource(R.drawable.ic_previous), stringResource(R.string.previous))
                }
                FilledIconButton(
                    { model.media(player, if (player.playing) MediaAction.Pause else MediaAction.Play) },
                    enabled = enabled && player.canPlayPause,
                ) {
                    Icon(
                        painterResource(if (player.playing) R.drawable.ic_pause else R.drawable.ic_play),
                        stringResource(if (player.playing) R.string.pause else R.string.play),
                    )
                }
                IconButton({ model.media(player, MediaAction.Next) }, enabled = enabled && player.canNext) {
                    Icon(painterResource(R.drawable.ic_next), stringResource(R.string.next))
                }
            }
        }
    }
}

/** The cover and title. With several players, tapping it lists them. */
@Composable
private fun PlayerPicker(
    model: MixerViewModel,
    player: Player,
    pc: PairedPc,
    enabled: Boolean,
    dimmed: Boolean,
    modifier: Modifier,
) {
    val several = model.players.size > 1
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(dimmed, enabled, several) { if (dimmed || !enabled || !several) open = false }
    val colors = MaterialTheme.colorScheme
    Box(modifier) {
        Surface(
            onClick = { open = true },
            modifier = Modifier.fillMaxHeight().padding(vertical = 4.dp),
            enabled = enabled && several,
            shape = RoundedCornerShape(12.dp),
            color = colors.surface,
        ) {
            Row(
                Modifier.padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Cover(player, pc)
                Column(Modifier.weight(1f)) {
                    Text(
                        player.title.ifEmpty { player.name },
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        listOf(player.artist, player.name).filter { it.isNotEmpty() }.joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (several) Icon(painterResource(R.drawable.ic_expand), stringResource(R.string.choose_player))
            }
        }
        DropdownMenu(
            open,
            onDismissRequest = { open = false },
            containerColor = colors.surfaceContainerHighest,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.5f)),
        ) {
            model.players.forEach { other ->
                DropdownMenuItem(
                    text = {
                        val title = if (other.title.isEmpty()) other.name else "${other.name} · ${other.title}"
                        Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    onClick = {
                        open = false
                        model.choosePlayer(other)
                    },
                    leadingIcon = {
                        if (other.id == player.id) Icon(painterResource(R.drawable.ic_check), null)
                    },
                )
            }
        }
    }
}

@Composable
private fun Cover(player: Player, pc: PairedPc) {
    Surface(
        Modifier.size(40.dp),
        shape = RoundedCornerShape(8.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        val art = player.art
        if (art == null) return@Surface NoCover()
        SubcomposeAsyncImage(
            rememberPcImage(pc, pc.artUrl(art)),
            null,
            Modifier.fillMaxSize(),
            contentScale = ContentScale.Crop,
            error = { NoCover() },
        )
    }
}

@Composable
private fun NoCover() {
    Box(contentAlignment = Alignment.Center) {
        Icon(painterResource(R.drawable.ic_music), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
