package com.pcaudiomixer.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.pcaudiomixer.R
import com.pcaudiomixer.data.Settings

private val DIM_CHOICES = listOf(0, 1, 2, 5, 10)

// Part of the main window, not a dialog, so dimming covers it too.
@Composable
fun SettingsScreen(
    settings: Settings,
    pcName: String,
    pcAddress: String,
    onChange: (Settings) -> Unit,
    onPairOther: () -> Unit,
    onForget: () -> Unit,
    onClose: () -> Unit,
) {
    Column(Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 8.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.settings), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            IconButton(onClose) { Icon(painterResource(R.drawable.ic_close), stringResource(R.string.close)) }
        }
        Row(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(48.dp),
        ) {
            Column(Modifier.weight(3f).widthIn(max = 640.dp)) {
                SectionTitle(R.string.display)
                Text(
                    stringResource(R.string.theme),
                    Modifier.padding(bottom = 8.dp),
                    style = MaterialTheme.typography.bodyLarge,
                )
                ThemePicker(settings.theme) { onChange(settings.copy(theme = it)) }
                Label(R.string.device_place, R.string.device_place_help, Modifier.padding(top = 16.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(false to R.string.below_faders, true to R.string.above_icons).forEach { (onTop, label) ->
                        FilterChip(
                            selected = settings.devicesOnTop == onTop,
                            onClick = { onChange(settings.copy(devicesOnTop = onTop)) },
                            label = { Text(stringResource(label)) },
                        )
                    }
                }
                Toggle(R.string.keep_on, R.string.keep_on_help, settings.keepScreenOn) {
                    onChange(settings.copy(keepScreenOn = it))
                }
                Toggle(R.string.pixel_shift, R.string.pixel_shift_help, settings.pixelShift) {
                    onChange(settings.copy(pixelShift = it))
                }
                Label(R.string.dim_after, R.string.dim_help, Modifier.padding(top = 12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    DIM_CHOICES.forEach { minutes ->
                        FilterChip(
                            selected = settings.dimAfterMinutes == minutes,
                            onClick = { onChange(settings.copy(dimAfterMinutes = minutes)) },
                            label = {
                                Text(if (minutes == 0) stringResource(R.string.never) else stringResource(R.string.minutes, minutes))
                            },
                        )
                    }
                }
            }
            Column(Modifier.weight(2f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SectionTitle(R.string.pc)
                Text(pcName, style = MaterialTheme.typography.bodyLarge)
                Text(pcAddress, color = MaterialTheme.colorScheme.onSurfaceVariant)
                OutlinedButton(onPairOther) { Text(stringResource(R.string.pair_other)) }
                OutlinedButton(onForget) { Text(stringResource(R.string.forget_pc)) }
            }
        }
    }
}

@Composable
private fun SectionTitle(text: Int) {
    Text(
        stringResource(text),
        Modifier.padding(vertical = 8.dp),
        style = MaterialTheme.typography.titleMedium,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
private fun Label(title: Int, help: Int, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text(stringResource(title), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(help),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun Toggle(title: Int, help: Int, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).toggleable(on, role = Role.Switch, onValueChange = onChange),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Label(title, help, Modifier.weight(1f))
        Switch(on, onCheckedChange = null)
    }
}
