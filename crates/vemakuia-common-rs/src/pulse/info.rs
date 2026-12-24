//! Typed replies of the `GET_*_INFO` commands, field order as in protocol 35.
//!
//! Each parser reads exactly one record; list replies are records back to back, so the parsers
//! must consume every field the server version sends. Fields newer than the negotiated version
//! are skipped as libpulse does. The encoders write the same layout for the stand-in server of
//! the tests.

use super::wire::{FormatInfo, Proplist, SampleSpec, TagReader, TagWriter, WireResult, NO_INDEX};

/// `GET_SERVER_INFO` reply.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerInfo {
    pub package_name: String,
    pub package_version: String,
    pub user_name: String,
    pub host_name: String,
    pub sample_spec: SampleSpec,
    pub default_sink: String,
    pub default_source: String,
    pub cookie: u32,
    pub channel_map: Vec<u8>,
}

/// One port of a sink or source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PortInfo {
    pub name: String,
    pub description: String,
    pub priority: u32,
    pub available: u32,
    pub availability_group: String,
    pub port_type: u32,
}

/// `GET_SINK_INFO(_LIST)` record; sources share the layout (see [`SourceInfo`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SinkInfo {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub sample_spec: SampleSpec,
    pub channel_map: Vec<u8>,
    pub owner_module: u32,
    pub volume: Vec<u32>,
    pub mute: bool,
    /// Sinks: index of the monitor source. Sources: index of the sink they monitor.
    pub monitor_index: u32,
    pub monitor_name: String,
    pub latency: u64,
    pub driver: String,
    pub flags: u32,
    pub props: Proplist,
    pub configured_latency: u64,
    pub base_volume: u32,
    pub state: u32,
    pub n_volume_steps: u32,
    pub card: u32,
    pub ports: Vec<PortInfo>,
    pub active_port: String,
    pub formats: Vec<FormatInfo>,
}

/// A capture device; the record is the sink layout with `monitor_*` naming the monitored sink.
pub type SourceInfo = SinkInfo;

impl SinkInfo {
    /// The best name to show: description, else the name.
    pub fn label(&self) -> &str {
        if self.description.is_empty() {
            &self.name
        } else {
            &self.description
        }
    }

    /// A source that only mirrors an output (`*.monitor`).
    pub fn is_monitor_source(&self) -> bool {
        self.monitor_index != NO_INDEX
            || self.name.ends_with(".monitor")
            || self.props.get("device.class") == Some("monitor")
    }
}

/// `GET_SINK_INPUT_INFO(_LIST)` record: one playback stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SinkInputInfo {
    pub index: u32,
    pub name: String,
    pub owner_module: u32,
    pub client: u32,
    pub sink: u32,
    pub sample_spec: SampleSpec,
    pub channel_map: Vec<u8>,
    pub volume: Vec<u32>,
    pub buffer_usec: u64,
    pub sink_usec: u64,
    pub resample_method: String,
    pub driver: String,
    pub mute: bool,
    pub props: Proplist,
    pub corked: bool,
    pub has_volume: bool,
    pub volume_writable: bool,
    pub format: FormatInfo,
}

/// `GET_SOURCE_OUTPUT_INFO(_LIST)` record: one recording stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceOutputInfo {
    pub index: u32,
    pub name: String,
    pub owner_module: u32,
    pub client: u32,
    pub source: u32,
    pub sample_spec: SampleSpec,
    pub channel_map: Vec<u8>,
    pub buffer_usec: u64,
    pub source_usec: u64,
    pub resample_method: String,
    pub driver: String,
    pub props: Proplist,
    pub corked: bool,
    pub volume: Vec<u32>,
    pub mute: bool,
    pub has_volume: bool,
    pub volume_writable: bool,
    pub format: FormatInfo,
}

// ---------------------------------------------------------------------------
// Parsers
// ---------------------------------------------------------------------------

pub fn parse_server_info(r: &mut TagReader<'_>, version: u32) -> WireResult<ServerInfo> {
    let mut s = ServerInfo {
        package_name: r.string_or_empty()?,
        package_version: r.string_or_empty()?,
        user_name: r.string_or_empty()?,
        host_name: r.string_or_empty()?,
        sample_spec: r.sample_spec()?,
        default_sink: r.string_or_empty()?,
        default_source: r.string_or_empty()?,
        cookie: r.u32()?,
        channel_map: Vec::new(),
    };
    if version >= 15 {
        s.channel_map = r.channel_map()?;
    }
    Ok(s)
}

fn parse_ports(r: &mut TagReader<'_>, version: u32) -> WireResult<(Vec<PortInfo>, String)> {
    let n = r.u32()?;
    if n as usize > 4096 {
        return Err(super::wire::WireError::Invalid("too many ports"));
    }
    let mut ports = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let mut p = PortInfo {
            name: r.string_or_empty()?,
            description: r.string_or_empty()?,
            priority: r.u32()?,
            ..Default::default()
        };
        if version >= 24 {
            p.available = r.u32()?;
        }
        if version >= 34 {
            p.availability_group = r.string_or_empty()?;
            p.port_type = r.u32()?;
        }
        ports.push(p);
    }
    let active = r.string_or_empty()?;
    Ok((ports, active))
}

fn parse_formats(r: &mut TagReader<'_>) -> WireResult<Vec<FormatInfo>> {
    let n = r.u8()?;
    (0..n).map(|_| r.format_info()).collect()
}

/// One sink record (`sink = true`) or source record.
pub fn parse_device(r: &mut TagReader<'_>, version: u32, sink: bool) -> WireResult<SinkInfo> {
    let mut d = SinkInfo {
        index: r.u32()?,
        name: r.string_or_empty()?,
        description: r.string_or_empty()?,
        sample_spec: r.sample_spec()?,
        channel_map: r.channel_map()?,
        owner_module: r.u32()?,
        volume: r.cvolume()?,
        mute: r.bool()?,
        monitor_index: r.u32()?,
        monitor_name: r.string_or_empty()?,
        latency: r.usec()?,
        driver: r.string_or_empty()?,
        flags: r.u32()?,
        ..Default::default()
    };
    if version >= 13 {
        d.props = r.proplist()?;
        d.configured_latency = r.usec()?;
    }
    if version >= 15 {
        d.base_volume = r.volume()?;
        d.state = r.u32()?;
        d.n_volume_steps = r.u32()?;
        d.card = r.u32()?;
    }
    if version >= 16 {
        let (ports, active) = parse_ports(r, version)?;
        d.ports = ports;
        d.active_port = active;
    }
    if (sink && version >= 21) || (!sink && version >= 22) {
        d.formats = parse_formats(r)?;
    }
    Ok(d)
}

pub fn parse_sink_input(r: &mut TagReader<'_>, version: u32) -> WireResult<SinkInputInfo> {
    let mut s = SinkInputInfo {
        index: r.u32()?,
        name: r.string_or_empty()?,
        owner_module: r.u32()?,
        client: r.u32()?,
        sink: r.u32()?,
        sample_spec: r.sample_spec()?,
        channel_map: r.channel_map()?,
        volume: r.cvolume()?,
        buffer_usec: r.usec()?,
        sink_usec: r.usec()?,
        resample_method: r.string_or_empty()?,
        driver: r.string_or_empty()?,
        has_volume: true,
        volume_writable: true,
        ..Default::default()
    };
    if version >= 11 {
        s.mute = r.bool()?;
    }
    if version >= 13 {
        s.props = r.proplist()?;
    }
    if version >= 19 {
        s.corked = r.bool()?;
    }
    if version >= 20 {
        s.has_volume = r.bool()?;
        s.volume_writable = r.bool()?;
    }
    if version >= 21 {
        s.format = r.format_info()?;
    }
    Ok(s)
}

pub fn parse_source_output(r: &mut TagReader<'_>, version: u32) -> WireResult<SourceOutputInfo> {
    let mut s = SourceOutputInfo {
        index: r.u32()?,
        name: r.string_or_empty()?,
        owner_module: r.u32()?,
        client: r.u32()?,
        source: r.u32()?,
        sample_spec: r.sample_spec()?,
        channel_map: r.channel_map()?,
        buffer_usec: r.usec()?,
        source_usec: r.usec()?,
        resample_method: r.string_or_empty()?,
        driver: r.string_or_empty()?,
        ..Default::default()
    };
    if version >= 13 {
        s.props = r.proplist()?;
    }
    if version >= 19 {
        s.corked = r.bool()?;
    }
    if version >= 22 {
        s.volume = r.cvolume()?;
        s.mute = r.bool()?;
        s.has_volume = r.bool()?;
        s.volume_writable = r.bool()?;
        s.format = r.format_info()?;
    }
    Ok(s)
}

/// Most records a list reply may hold; more is a broken or hostile server.
pub const MAX_LIST_ENTRIES: usize = 4096;

/// Every record of a list reply (at most [`MAX_LIST_ENTRIES`]).
pub fn parse_list<T>(
    r: &mut TagReader<'_>,
    mut one: impl FnMut(&mut TagReader<'_>) -> WireResult<T>,
) -> WireResult<Vec<T>> {
    let mut out = Vec::new();
    while !r.eof() {
        if out.len() >= MAX_LIST_ENTRIES {
            return Err(super::wire::WireError::Invalid("too many list entries"));
        }
        out.push(one(r)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Encoders (protocol 35 layout)
// ---------------------------------------------------------------------------

pub fn put_server_info(w: &mut TagWriter, s: &ServerInfo) {
    w.string(Some(&s.package_name))
        .string(Some(&s.package_version))
        .string(Some(&s.user_name))
        .string(Some(&s.host_name))
        .sample_spec(s.sample_spec)
        .string(Some(&s.default_sink))
        .string(Some(&s.default_source))
        .u32(s.cookie)
        .channel_map(&s.channel_map);
}

/// Empty optional strings travel as the null string, as the server sends them.
fn opt(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

pub fn put_device(w: &mut TagWriter, d: &SinkInfo) {
    w.u32(d.index)
        .string(Some(&d.name))
        .string(Some(&d.description))
        .sample_spec(d.sample_spec)
        .channel_map(&d.channel_map)
        .u32(d.owner_module)
        .cvolume(&d.volume)
        .bool(d.mute)
        .u32(d.monitor_index)
        .string(opt(&d.monitor_name))
        .usec(d.latency)
        .string(Some(&d.driver))
        .u32(d.flags)
        .proplist(&d.props)
        .usec(d.configured_latency)
        .volume(d.base_volume)
        .u32(d.state)
        .u32(d.n_volume_steps)
        .u32(d.card)
        .u32(d.ports.len() as u32);
    for p in &d.ports {
        w.string(Some(&p.name))
            .string(Some(&p.description))
            .u32(p.priority)
            .u32(p.available)
            .string(Some(&p.availability_group))
            .u32(p.port_type);
    }
    w.string(opt(&d.active_port)).u8(d.formats.len() as u8);
    for f in &d.formats {
        w.format_info(f);
    }
}

pub fn put_sink_input(w: &mut TagWriter, s: &SinkInputInfo) {
    w.u32(s.index)
        .string(Some(&s.name))
        .u32(s.owner_module)
        .u32(s.client)
        .u32(s.sink)
        .sample_spec(s.sample_spec)
        .channel_map(&s.channel_map)
        .cvolume(&s.volume)
        .usec(s.buffer_usec)
        .usec(s.sink_usec)
        .string(Some(&s.resample_method))
        .string(Some(&s.driver))
        .bool(s.mute)
        .proplist(&s.props)
        .bool(s.corked)
        .bool(s.has_volume)
        .bool(s.volume_writable)
        .format_info(&s.format);
}

pub fn put_source_output(w: &mut TagWriter, s: &SourceOutputInfo) {
    w.u32(s.index)
        .string(Some(&s.name))
        .u32(s.owner_module)
        .u32(s.client)
        .u32(s.source)
        .sample_spec(s.sample_spec)
        .channel_map(&s.channel_map)
        .usec(s.buffer_usec)
        .usec(s.source_usec)
        .string(Some(&s.resample_method))
        .string(Some(&s.driver))
        .proplist(&s.props)
        .bool(s.corked)
        .cvolume(&s.volume)
        .bool(s.mute)
        .bool(s.has_volume)
        .bool(s.volume_writable)
        .format_info(&s.format);
}

#[cfg(test)]
mod tests {
    use super::super::wire::TagReader;
    use super::*;

    #[test]
    fn list_and_proplist_sizes_are_capped() {
        let mut w = TagWriter::new();
        for i in 0..=MAX_LIST_ENTRIES as u32 {
            w.u32(i);
        }
        let mut r = TagReader::new(w.payload());
        assert!(parse_list(&mut r, |r| r.u32()).is_err(), "one past the cap");
        let mut w = TagWriter::new();
        for i in 0..MAX_LIST_ENTRIES as u32 {
            w.u32(i);
        }
        let mut r = TagReader::new(w.payload());
        assert_eq!(parse_list(&mut r, |r| r.u32()).unwrap().len(), MAX_LIST_ENTRIES);

        let pairs: Vec<(String, String)> =
            (0..=super::super::wire::MAX_PROPLIST_ENTRIES).map(|i| (format!("k{i}"), "v".into())).collect();
        let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let mut w = TagWriter::new();
        w.proplist(&Proplist::from_pairs(&refs));
        assert!(TagReader::new(w.payload()).proplist().is_err());
        let mut w = TagWriter::new();
        w.proplist(&Proplist::from_pairs(&refs[1..]));
        assert_eq!(TagReader::new(w.payload()).proplist().unwrap().0.len(), refs.len() - 1);
    }
}
