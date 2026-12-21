//! Transport-neutral Philips Hue CLIP v2 client core.
//!
//! The crate deliberately stops at HTTP-shaped messages. A runtime can bind the
//! transport to blocking sockets, async TLS, a simulator, or a capability cage
//! without changing the Hue request/response semantics.

#![forbid(unsafe_code)]

use coding_adventures_json_serializer::serialize;
use coding_adventures_json_value::{parse as parse_json, JsonNumber, JsonValue};
use coding_adventures_zeroize::Zeroize;
use http_core::{find_header, Header};
use hue_core::{
    validate_brightness, HueBridgeResource, HueButtonResource, HueButtonStateUpdate, HueCommand,
    HueCommandPlan, HueDeviceResource, HueGroupedLightResource, HueGroupedLightStateUpdate,
    HueLightResource, HueLightStateUpdate, HueMethod, HueMotionResource, HueMotionStateUpdate,
    HueRequest, HueRequestBody, HueResourceId, HueResourceRef, HueResourceType, HueRoomResource,
    HueSceneAction, HueSceneResource, HueStateUpdate, HueZoneResource, CLIP_V2_EVENT_STREAM_PATH,
    CLIP_V2_RESOURCE_ROOT, HUE_APPLICATION_KEY_HEADER,
};
use std::fmt;

const CONTENT_TYPE_JSON: &str = "application/json";
const ACCEPT_EVENT_STREAM: &str = "text/event-stream";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HueClientError {
    MissingApplicationKey,
    InvalidRequest {
        message: String,
    },
    JsonEncode {
        message: String,
    },
    JsonDecode {
        message: String,
    },
    UnexpectedJson {
        message: String,
    },
    HttpStatus {
        status: u16,
        errors: Vec<HueApiError>,
    },
    ApiErrors(Vec<HueApiError>),
    Transport {
        message: String,
    },
}

impl HueClientError {
    pub fn transport(message: impl Into<String>) -> Self {
        Self::Transport {
            message: message.into(),
        }
    }

    fn unexpected_json(message: impl Into<String>) -> Self {
        Self::UnexpectedJson {
            message: message.into(),
        }
    }
}

impl fmt::Display for HueClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApplicationKey => write!(f, "Hue application key is required"),
            Self::InvalidRequest { message } => write!(f, "invalid Hue request: {message}"),
            Self::JsonEncode { message } => write!(f, "failed to encode Hue JSON: {message}"),
            Self::JsonDecode { message } => write!(f, "failed to decode Hue JSON: {message}"),
            Self::UnexpectedJson { message } => write!(f, "unexpected Hue JSON shape: {message}"),
            Self::HttpStatus { status, errors } => {
                write!(f, "Hue bridge returned HTTP {status}")?;
                if !errors.is_empty() {
                    write!(f, " with {} API error(s)", errors.len())?;
                }
                Ok(())
            }
            Self::ApiErrors(errors) => {
                write!(f, "Hue bridge returned {} API error(s)", errors.len())
            }
            Self::Transport { message } => write!(f, "Hue transport failed: {message}"),
        }
    }
}

impl std::error::Error for HueClientError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HueApiError {
    pub error_type: Option<String>,
    pub address: Option<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HueRegistrationResult {
    pub application_key: String,
    pub client_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HueEnvelope {
    pub data: Vec<JsonValue>,
    pub errors: Vec<HueApiError>,
}

impl HueEnvelope {
    pub fn ensure_success(self) -> Result<Self, HueClientError> {
        if self.errors.is_empty() {
            Ok(self)
        } else {
            Err(HueClientError::ApiErrors(self.errors))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HueSnapshot {
    pub bridges: Vec<HueBridgeResource>,
    pub devices: Vec<HueDeviceResource>,
    pub lights: Vec<HueLightResource>,
    pub grouped_lights: Vec<HueGroupedLightResource>,
    pub rooms: Vec<HueRoomResource>,
    pub zones: Vec<HueZoneResource>,
    pub scenes: Vec<HueSceneResource>,
    pub motions: Vec<HueMotionResource>,
    pub buttons: Vec<HueButtonResource>,
}

impl HueSnapshot {
    pub fn from_envelope(envelope: &HueEnvelope) -> Result<Self, HueClientError> {
        Ok(Self {
            bridges: parse_bridges_from_envelope(envelope)?,
            devices: parse_devices_from_envelope(envelope)?,
            lights: parse_lights_from_envelope(envelope)?,
            grouped_lights: parse_grouped_lights_from_envelope(envelope)?,
            rooms: parse_rooms_from_envelope(envelope)?,
            zones: parse_zones_from_envelope(envelope)?,
            scenes: parse_scenes_from_envelope(envelope)?,
            motions: parse_motion_resources_from_envelope(envelope)?,
            buttons: parse_button_resources_from_envelope(envelope)?,
        })
    }

    pub fn resource_count(&self) -> usize {
        self.bridges.len()
            + self.devices.len()
            + self.lights.len()
            + self.grouped_lights.len()
            + self.rooms.len()
            + self.zones.len()
            + self.scenes.len()
            + self.motions.len()
            + self.buttons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.resource_count() == 0
    }

    pub fn summary(&self) -> HueSnapshotSummary {
        HueSnapshotSummary::from_snapshot(self)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HueSnapshotSummary {
    pub total_resources: usize,
    pub bridge_resources: usize,
    pub device_resources: usize,
    pub light_resources: usize,
    pub grouped_light_resources: usize,
    pub room_resources: usize,
    pub zone_resources: usize,
    pub scene_resources: usize,
    pub motion_resources: usize,
    pub button_resources: usize,
    pub device_service_refs: usize,
    pub area_child_refs: usize,
    pub area_service_refs: usize,
    pub scene_actions: usize,
    pub stateful_scene_actions: usize,
    pub desired_scene_state_fields: usize,
    pub stateful_light_resources: usize,
    pub stateful_grouped_light_resources: usize,
    pub motion_resources_with_state: usize,
    pub button_resources_with_state: usize,
}

impl HueSnapshotSummary {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_snapshot(snapshot: &HueSnapshot) -> Self {
        let mut summary = Self {
            total_resources: snapshot.resource_count(),
            bridge_resources: snapshot.bridges.len(),
            device_resources: snapshot.devices.len(),
            light_resources: snapshot.lights.len(),
            grouped_light_resources: snapshot.grouped_lights.len(),
            room_resources: snapshot.rooms.len(),
            zone_resources: snapshot.zones.len(),
            scene_resources: snapshot.scenes.len(),
            motion_resources: snapshot.motions.len(),
            button_resources: snapshot.buttons.len(),
            ..Self::empty()
        };

        summary.device_service_refs = snapshot
            .devices
            .iter()
            .map(|device| device.services.len())
            .sum();
        summary.area_child_refs = snapshot
            .rooms
            .iter()
            .map(|room| room.children.len())
            .sum::<usize>()
            + snapshot
                .zones
                .iter()
                .map(|zone| zone.children.len())
                .sum::<usize>();
        summary.area_service_refs = snapshot
            .rooms
            .iter()
            .map(|room| room.services.len())
            .sum::<usize>()
            + snapshot
                .zones
                .iter()
                .map(|zone| zone.services.len())
                .sum::<usize>();
        summary.scene_actions = snapshot
            .scenes
            .iter()
            .map(|scene| scene.actions.len())
            .sum();
        summary.stateful_scene_actions = snapshot
            .scenes
            .iter()
            .flat_map(|scene| scene.actions.iter())
            .filter(|action| action.has_state())
            .count();
        summary.desired_scene_state_fields = snapshot
            .scenes
            .iter()
            .flat_map(|scene| scene.actions.iter())
            .map(HueSceneAction::state_field_count)
            .sum();
        summary.stateful_light_resources = snapshot
            .lights
            .iter()
            .filter(|light| {
                light.on.is_some()
                    || light.brightness.is_some()
                    || light.color_temperature_mirek.is_some()
            })
            .count();
        summary.stateful_grouped_light_resources = snapshot
            .grouped_lights
            .iter()
            .filter(|grouped_light| {
                grouped_light.on.is_some() || grouped_light.brightness.is_some()
            })
            .count();
        summary.motion_resources_with_state = snapshot
            .motions
            .iter()
            .filter(|motion| motion.motion.is_some() || motion.motion_valid.is_some())
            .count();
        summary.button_resources_with_state = snapshot
            .buttons
            .iter()
            .filter(|button| button.last_event.is_some())
            .count();

        summary
    }

    pub fn is_empty(&self) -> bool {
        self.total_resources == 0
    }

    pub fn has_lighting_resources(&self) -> bool {
        self.light_resources > 0 || self.grouped_light_resources > 0
    }

    pub fn lighting_resource_count(&self) -> usize {
        self.light_resources + self.grouped_light_resources
    }

    pub fn mixes_direct_and_grouped_light_resources(&self) -> bool {
        self.light_resources > 0 && self.grouped_light_resources > 0
    }

    pub fn has_area_resources(&self) -> bool {
        self.room_resources > 0 || self.zone_resources > 0
    }

    pub fn area_resource_count(&self) -> usize {
        self.room_resources + self.zone_resources
    }

    pub fn has_scene_actions(&self) -> bool {
        self.scene_actions > 0
    }

    pub fn has_relationship_refs(&self) -> bool {
        self.device_service_refs > 0 || self.area_child_refs > 0 || self.area_service_refs > 0
    }

    pub fn has_scene_state_projection(&self) -> bool {
        self.stateful_scene_actions > 0 || self.desired_scene_state_fields > 0
    }

    pub fn has_sensor_or_input_resources(&self) -> bool {
        self.motion_resources > 0 || self.button_resources > 0
    }

    pub fn sensor_or_input_resource_count(&self) -> usize {
        self.motion_resources + self.button_resources
    }

    pub fn projectable_resource_count(&self) -> usize {
        self.lighting_resource_count()
            + self.scene_resources
            + self.sensor_or_input_resource_count()
    }

    pub fn has_projectable_resources(&self) -> bool {
        self.projectable_resource_count() > 0
    }

    pub fn has_state_projection(&self) -> bool {
        self.stateful_light_resources > 0
            || self.stateful_grouped_light_resources > 0
            || self.motion_resources_with_state > 0
            || self.button_resources_with_state > 0
            || self.stateful_scene_actions > 0
    }

    pub fn has_partial_lighting_state_projection(&self) -> bool {
        let lighting_resources = self.lighting_resource_count();
        let stateful_lighting_resources =
            self.stateful_light_resources + self.stateful_grouped_light_resources;
        stateful_lighting_resources > 0 && stateful_lighting_resources < lighting_resources
    }

    pub fn readiness(self) -> HueSnapshotReadinessSummary {
        HueSnapshotReadinessSummary::from_summary(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HueSnapshotReadinessSummary {
    pub snapshot_summary: HueSnapshotSummary,
    pub required_check_count: usize,
    pub passed_check_count: usize,
    pub missing_check_count: usize,
    pub bridge_identity_ready: bool,
    pub lighting_surface_ready: bool,
    pub relationship_refs_ready: bool,
    pub scene_projection_ready: bool,
    pub sensor_or_input_surface_ready: bool,
    pub state_projection_ready: bool,
    pub snapshot_ready: bool,
}

impl HueSnapshotReadinessSummary {
    pub fn from_snapshot(snapshot: &HueSnapshot) -> Self {
        Self::from_summary(snapshot.summary())
    }

    pub fn from_summary(snapshot_summary: HueSnapshotSummary) -> Self {
        let bridge_identity_ready = snapshot_summary.bridge_resources > 0;
        let lighting_surface_ready = snapshot_summary.has_lighting_resources();
        let relationship_refs_ready = snapshot_summary.has_relationship_refs();
        let scene_projection_ready = snapshot_summary.has_scene_state_projection();
        let sensor_or_input_surface_ready = snapshot_summary.has_sensor_or_input_resources();
        let state_projection_ready = snapshot_summary.has_state_projection();
        let projectable_resources_ready = snapshot_summary.has_projectable_resources();
        let checks = [
            bridge_identity_ready,
            lighting_surface_ready,
            relationship_refs_ready,
            scene_projection_ready,
            sensor_or_input_surface_ready,
            state_projection_ready,
            projectable_resources_ready,
        ];
        let passed_check_count = checks.iter().filter(|ready| **ready).count();
        let required_check_count = checks.len();
        let missing_check_count = required_check_count - passed_check_count;
        let snapshot_ready = missing_check_count == 0;

        Self {
            snapshot_summary,
            required_check_count,
            passed_check_count,
            missing_check_count,
            bridge_identity_ready,
            lighting_surface_ready,
            relationship_refs_ready,
            scene_projection_ready,
            sensor_or_input_surface_ready,
            state_projection_ready,
            snapshot_ready,
        }
    }

    pub fn is_snapshot_ready(self) -> bool {
        self.snapshot_ready
    }

    pub fn has_missing_checks(self) -> bool {
        self.missing_check_count > 0
    }

    pub fn needs_bridge_identity(self) -> bool {
        !self.bridge_identity_ready
    }

    pub fn needs_lighting_surface(self) -> bool {
        !self.lighting_surface_ready
    }

    pub fn needs_relationship_refs(self) -> bool {
        !self.relationship_refs_ready
    }

    pub fn needs_scene_projection(self) -> bool {
        !self.scene_projection_ready
    }

    pub fn needs_sensor_or_input_surface(self) -> bool {
        !self.sensor_or_input_surface_ready
    }

    pub fn needs_state_projection(self) -> bool {
        !self.state_projection_ready
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HueEventRecord {
    pub id: Option<String>,
    pub event_type: Option<String>,
    pub creation_time: Option<String>,
    pub data: Vec<JsonValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HueEventStreamBatch {
    pub sse_id: Option<String>,
    pub sse_event_type: Option<String>,
    pub retry_ms: Option<u64>,
    pub events: Vec<HueEventRecord>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HueEventStreamSummary {
    pub total_batches: usize,
    pub batches_with_sse_id: usize,
    pub batches_with_sse_event_type: usize,
    pub batches_with_retry_hint: usize,
    pub total_event_records: usize,
    pub records_with_creation_time: usize,
    pub records_with_data: usize,
    pub empty_records: usize,
    pub total_resource_items: usize,
    pub bridge_resource_items: usize,
    pub device_resource_items: usize,
    pub light_resource_items: usize,
    pub grouped_light_resource_items: usize,
    pub room_resource_items: usize,
    pub zone_resource_items: usize,
    pub scene_resource_items: usize,
    pub motion_resource_items: usize,
    pub button_resource_items: usize,
    pub smart_scene_resource_items: usize,
    pub unknown_resource_items: usize,
    pub max_records_per_batch: usize,
}

impl HueEventStreamSummary {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_batches<'a, I>(batches: I) -> Self
    where
        I: IntoIterator<Item = &'a HueEventStreamBatch>,
    {
        let mut summary = Self::empty();
        for batch in batches {
            summary.total_batches += 1;
            if batch.sse_id.is_some() {
                summary.batches_with_sse_id += 1;
            }
            if batch.sse_event_type.is_some() {
                summary.batches_with_sse_event_type += 1;
            }
            if batch.retry_ms.is_some() {
                summary.batches_with_retry_hint += 1;
            }
            summary.max_records_per_batch = summary.max_records_per_batch.max(batch.events.len());

            for event in &batch.events {
                summary.total_event_records += 1;
                if event.creation_time.is_some() {
                    summary.records_with_creation_time += 1;
                }
                if event.data.is_empty() {
                    summary.empty_records += 1;
                } else {
                    summary.records_with_data += 1;
                    summary.total_resource_items += event.data.len();
                    for resource in &event.data {
                        summary.record_resource_item(resource);
                    }
                }
            }
        }
        summary
    }

    pub fn is_empty(&self) -> bool {
        self.total_batches == 0
    }

    pub fn has_retry_hints(&self) -> bool {
        self.batches_with_retry_hint > 0
    }

    pub fn has_resource_items(&self) -> bool {
        self.total_resource_items > 0
    }

    pub fn has_empty_records(&self) -> bool {
        self.empty_records > 0
    }

    pub fn has_unknown_resource_items(&self) -> bool {
        self.unknown_resource_items > 0
    }

    pub fn typed_resource_item_count(&self) -> usize {
        self.total_resource_items
            .saturating_sub(self.unknown_resource_items)
    }

    pub fn has_typed_resource_items(&self) -> bool {
        self.typed_resource_item_count() > 0
    }

    pub fn has_multiple_resource_types(&self) -> bool {
        usize::from(self.bridge_resource_items > 0)
            + usize::from(self.device_resource_items > 0)
            + usize::from(self.light_resource_items > 0)
            + usize::from(self.grouped_light_resource_items > 0)
            + usize::from(self.room_resource_items > 0)
            + usize::from(self.zone_resource_items > 0)
            + usize::from(self.scene_resource_items > 0)
            + usize::from(self.motion_resource_items > 0)
            + usize::from(self.button_resource_items > 0)
            + usize::from(self.smart_scene_resource_items > 0)
            + usize::from(self.unknown_resource_items > 0)
            > 1
    }

    fn record_resource_item(&mut self, resource: &JsonValue) {
        match object_string_field(resource, "type").map(HueResourceType::from_hue_type) {
            Some(HueResourceType::Bridge) => self.bridge_resource_items += 1,
            Some(HueResourceType::Device) => self.device_resource_items += 1,
            Some(HueResourceType::Light) => self.light_resource_items += 1,
            Some(HueResourceType::GroupedLight) => self.grouped_light_resource_items += 1,
            Some(HueResourceType::Room) => self.room_resource_items += 1,
            Some(HueResourceType::Zone) => self.zone_resource_items += 1,
            Some(HueResourceType::Scene) => self.scene_resource_items += 1,
            Some(HueResourceType::Motion) => self.motion_resource_items += 1,
            Some(HueResourceType::Button) => self.button_resource_items += 1,
            Some(HueResourceType::SmartScene) => self.smart_scene_resource_items += 1,
            Some(HueResourceType::Unknown(_)) | None => self.unknown_resource_items += 1,
        }
    }
}

#[derive(Debug, Default)]
pub struct HueEventStreamDecoder {
    current: PartialSseEvent,
    pending_line: String,
}

impl HueEventStreamDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<HueEventStreamBatch>, HueClientError> {
        let text = std::str::from_utf8(chunk).map_err(|error| HueClientError::JsonDecode {
            message: error.to_string(),
        })?;
        self.feed_str(text)
    }

    pub fn feed_str(&mut self, chunk: &str) -> Result<Vec<HueEventStreamBatch>, HueClientError> {
        let mut batches = Vec::new();
        for segment in chunk.split_inclusive('\n') {
            if let Some(line) = segment.strip_suffix('\n') {
                self.pending_line
                    .push_str(line.strip_suffix('\r').unwrap_or(line));
                self.finish_line(&mut batches)?;
            } else {
                self.pending_line.push_str(segment);
            }
        }
        Ok(batches)
    }

    pub fn finish(&mut self) -> Result<Vec<HueEventStreamBatch>, HueClientError> {
        let mut batches = Vec::new();
        if !self.pending_line.is_empty() {
            self.finish_line(&mut batches)?;
        }
        if let Some(batch) = self.current.finish()? {
            batches.push(batch);
        }
        Ok(batches)
    }

    fn finish_line(
        &mut self,
        batches: &mut Vec<HueEventStreamBatch>,
    ) -> Result<(), HueClientError> {
        let line = std::mem::take(&mut self.pending_line);
        if line.is_empty() {
            if let Some(batch) = self.current.finish()? {
                batches.push(batch);
            }
        } else {
            self.current.push_line(&line)?;
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct HueHttpRequest {
    pub method: HueMethod,
    pub path: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

impl fmt::Debug for HueHttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers: Vec<_> = self
            .headers
            .iter()
            .map(|header| {
                if header.name.eq_ignore_ascii_case(HUE_APPLICATION_KEY_HEADER) {
                    Header {
                        name: header.name.clone(),
                        value: "[REDACTED]".to_string(),
                    }
                } else {
                    header.clone()
                }
            })
            .collect();
        f.debug_struct("HueHttpRequest")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("headers", &headers)
            .field("body", &self.body)
            .finish()
    }
}

impl Drop for HueHttpRequest {
    fn drop(&mut self) {
        for header in &mut self.headers {
            if header.name.eq_ignore_ascii_case(HUE_APPLICATION_KEY_HEADER) {
                header.value.zeroize();
            }
        }
    }
}

impl HueHttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        find_header(&self.headers, name)
    }

    pub fn method_name(&self) -> &'static str {
        hue_method_name(self.method)
    }

    pub fn has_body(&self) -> bool {
        !self.body.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HueHttpResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
}

impl HueHttpResponse {
    pub fn json(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![Header {
                name: "Content-Type".to_string(),
                value: CONTENT_TYPE_JSON.to_string(),
            }],
            body: body.into(),
        }
    }
}

pub trait HueTransport {
    fn send(&mut self, request: HueHttpRequest) -> Result<HueHttpResponse, HueClientError>;
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct HueClientConfig {
    pub application_key: Option<String>,
}

impl fmt::Debug for HueClientConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HueClientConfig")
            .field(
                "application_key",
                &self.application_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl Drop for HueClientConfig {
    fn drop(&mut self) {
        if let Some(application_key) = &mut self.application_key {
            application_key.zeroize();
        }
    }
}

impl HueClientConfig {
    pub fn paired(application_key: impl Into<String>) -> Self {
        Self {
            application_key: Some(application_key.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HueClient<T> {
    config: HueClientConfig,
    transport: T,
}

impl<T> HueClient<T> {
    pub fn new(config: HueClientConfig, transport: T) -> Self {
        Self { config, transport }
    }

    pub fn into_transport(self) -> T {
        self.transport
    }
}

impl<T: HueTransport> HueClient<T> {
    pub fn register_application(
        &mut self,
        app_name: impl Into<String>,
        instance_name: impl Into<String>,
    ) -> Result<HueRegistrationResult, HueClientError> {
        let response = self
            .transport
            .send(registration_request(app_name, instance_name)?)?;
        ensure_success_status(&response)?;
        parse_registration_response(&response.body)
    }

    pub fn get_resources(&mut self) -> Result<HueEnvelope, HueClientError> {
        let response = self
            .transport
            .send(resource_snapshot_request(self.application_key()?)?)?;
        parse_envelope_response(response)
    }

    pub fn get_snapshot(&mut self) -> Result<HueSnapshot, HueClientError> {
        let envelope = self.get_resources()?;
        HueSnapshot::from_envelope(&envelope)
    }

    pub fn get_collection(
        &mut self,
        resource_type: HueResourceType,
    ) -> Result<HueEnvelope, HueClientError> {
        let response = self.transport.send(resource_collection_request(
            self.application_key()?,
            &resource_type,
        )?)?;
        parse_envelope_response(response)
    }

    pub fn get_light_resources(&mut self) -> Result<Vec<HueLightResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Light)?;
        parse_lights_from_envelope(&envelope)
    }

    pub fn get_grouped_light_resources(
        &mut self,
    ) -> Result<Vec<HueGroupedLightResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::GroupedLight)?;
        parse_grouped_lights_from_envelope(&envelope)
    }

    pub fn get_room_resources(&mut self) -> Result<Vec<HueRoomResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Room)?;
        parse_rooms_from_envelope(&envelope)
    }

    pub fn get_zone_resources(&mut self) -> Result<Vec<HueZoneResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Zone)?;
        parse_zones_from_envelope(&envelope)
    }

    pub fn get_scene_resources(&mut self) -> Result<Vec<HueSceneResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Scene)?;
        parse_scenes_from_envelope(&envelope)
    }

    pub fn get_motion_resources(&mut self) -> Result<Vec<HueMotionResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Motion)?;
        parse_motion_resources_from_envelope(&envelope)
    }

    pub fn get_button_resources(&mut self) -> Result<Vec<HueButtonResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Button)?;
        parse_button_resources_from_envelope(&envelope)
    }

    pub fn get_bridge_resources(&mut self) -> Result<Vec<HueBridgeResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Bridge)?;
        parse_bridges_from_envelope(&envelope)
    }

    pub fn get_device_resources(&mut self) -> Result<Vec<HueDeviceResource>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Device)?;
        parse_devices_from_envelope(&envelope)
    }

    pub fn get_light_state_updates(&mut self) -> Result<Vec<HueLightStateUpdate>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Light)?;
        parse_light_state_updates_from_envelope(&envelope)
    }

    pub fn get_grouped_light_state_updates(
        &mut self,
    ) -> Result<Vec<HueGroupedLightStateUpdate>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::GroupedLight)?;
        parse_grouped_light_state_updates_from_envelope(&envelope)
    }

    pub fn get_motion_state_updates(
        &mut self,
    ) -> Result<Vec<HueMotionStateUpdate>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Motion)?;
        parse_motion_state_updates_from_envelope(&envelope)
    }

    pub fn get_button_state_updates(
        &mut self,
    ) -> Result<Vec<HueButtonStateUpdate>, HueClientError> {
        let envelope = self.get_collection(HueResourceType::Button)?;
        parse_button_state_updates_from_envelope(&envelope)
    }

    pub fn get_state_updates(&mut self) -> Result<Vec<HueStateUpdate>, HueClientError> {
        let envelope = self.get_resources()?;
        parse_state_updates_from_envelope(&envelope)
    }

    pub fn send_command(&mut self, command: HueCommand) -> Result<HueEnvelope, HueClientError> {
        let request = command.to_request();
        let response = self
            .transport
            .send(hue_request_to_http(request, Some(self.application_key()?))?)?;
        parse_envelope_response(response)
    }

    pub fn send_command_plan(
        &mut self,
        plan: &HueCommandPlan,
    ) -> Result<Vec<HueEnvelope>, HueClientError> {
        if plan.is_empty() {
            return Ok(Vec::new());
        }
        let application_key = self.application_key()?.to_string();
        send_command_plan(&mut self.transport, &application_key, plan)
    }

    pub fn event_stream_request(&self) -> Result<HueHttpRequest, HueClientError> {
        event_stream_request(self.application_key()?)
    }

    fn application_key(&self) -> Result<&str, HueClientError> {
        self.config
            .application_key
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or(HueClientError::MissingApplicationKey)
    }
}

pub fn registration_request(
    app_name: impl Into<String>,
    instance_name: impl Into<String>,
) -> Result<HueHttpRequest, HueClientError> {
    hue_request_to_http(
        HueRequest {
            method: HueMethod::Post,
            path: "/api".to_string(),
            body: Some(HueRequestBody::RegisterApplication {
                app_name: app_name.into(),
                instance_name: instance_name.into(),
            }),
        },
        None,
    )
}

pub fn resource_snapshot_request(application_key: &str) -> Result<HueHttpRequest, HueClientError> {
    hue_request_to_http(
        HueRequest {
            method: HueMethod::Get,
            path: CLIP_V2_RESOURCE_ROOT.to_string(),
            body: None,
        },
        Some(application_key),
    )
}

pub fn resource_collection_request(
    application_key: &str,
    resource_type: &HueResourceType,
) -> Result<HueHttpRequest, HueClientError> {
    hue_request_to_http(
        HueRequest {
            method: HueMethod::Get,
            path: HueResourceRef::collection_path(resource_type),
            body: None,
        },
        Some(application_key),
    )
}

pub fn resource_request(
    application_key: &str,
    resource: &HueResourceRef,
) -> Result<HueHttpRequest, HueClientError> {
    hue_request_to_http(
        HueRequest {
            method: HueMethod::Get,
            path: resource.path(),
            body: None,
        },
        Some(application_key),
    )
}

pub fn event_stream_request(application_key: &str) -> Result<HueHttpRequest, HueClientError> {
    let mut request = hue_request_to_http(
        HueRequest {
            method: HueMethod::Get,
            path: CLIP_V2_EVENT_STREAM_PATH.to_string(),
            body: None,
        },
        Some(application_key),
    )?;
    request.headers.push(Header {
        name: "Accept".to_string(),
        value: ACCEPT_EVENT_STREAM.to_string(),
    });
    Ok(request)
}

pub fn send_command_plan<T: HueTransport>(
    transport: &mut T,
    application_key: &str,
    plan: &HueCommandPlan,
) -> Result<Vec<HueEnvelope>, HueClientError> {
    let mut envelopes = Vec::with_capacity(plan.commands.len());
    for command in &plan.commands {
        let response = transport.send(hue_request_to_http(
            command.to_request(),
            Some(application_key),
        )?)?;
        envelopes.push(parse_envelope_response(response)?);
    }
    Ok(envelopes)
}

pub fn hue_request_to_http(
    request: HueRequest,
    application_key: Option<&str>,
) -> Result<HueHttpRequest, HueClientError> {
    let mut headers = Vec::new();
    if let Some(application_key) = application_key {
        let application_key = application_key.trim();
        if application_key.is_empty() {
            return Err(HueClientError::MissingApplicationKey);
        }
        headers.push(Header {
            name: HUE_APPLICATION_KEY_HEADER.to_string(),
            value: application_key.to_string(),
        });
    }

    let body = match request.body {
        Some(body) => encode_request_body(&body)?.into_bytes(),
        None => Vec::new(),
    };

    if !body.is_empty() {
        headers.push(Header {
            name: "Content-Type".to_string(),
            value: CONTENT_TYPE_JSON.to_string(),
        });
        headers.push(Header {
            name: "Content-Length".to_string(),
            value: body.len().to_string(),
        });
    }

    Ok(HueHttpRequest {
        method: request.method,
        path: request.path,
        headers,
        body,
    })
}

pub fn hue_method_name(method: HueMethod) -> &'static str {
    match method {
        HueMethod::Get => "GET",
        HueMethod::Post => "POST",
        HueMethod::Put => "PUT",
        HueMethod::Delete => "DELETE",
    }
}

pub fn encode_request_body(body: &HueRequestBody) -> Result<String, HueClientError> {
    let value = match body {
        HueRequestBody::RegisterApplication {
            app_name,
            instance_name,
        } => JsonValue::Object(vec![
            (
                "devicetype".to_string(),
                JsonValue::String(format!("{app_name}#{instance_name}")),
            ),
            ("generateclientkey".to_string(), JsonValue::Bool(true)),
        ]),
        HueRequestBody::SetOn { on } => JsonValue::Object(vec![(
            "on".to_string(),
            JsonValue::Object(vec![("on".to_string(), JsonValue::Bool(*on))]),
        )]),
        HueRequestBody::SetBrightness { brightness } => {
            let brightness = validate_brightness(u16::from(*brightness)).map_err(|error| {
                HueClientError::InvalidRequest {
                    message: error.to_string(),
                }
            })?;
            JsonValue::Object(vec![(
                "dimming".to_string(),
                JsonValue::Object(vec![(
                    "brightness".to_string(),
                    JsonValue::Number(JsonNumber::Integer(i64::from(brightness))),
                )]),
            )])
        }
        HueRequestBody::SetColorTemperature { mirek } => JsonValue::Object(vec![(
            "color_temperature".to_string(),
            JsonValue::Object(vec![(
                "mirek".to_string(),
                JsonValue::Number(JsonNumber::Integer(i64::from(*mirek))),
            )]),
        )]),
        HueRequestBody::RecallScene => JsonValue::Object(vec![(
            "recall".to_string(),
            JsonValue::Object(vec![(
                "action".to_string(),
                JsonValue::String("active".to_string()),
            )]),
        )]),
    };

    serialize(&value).map_err(|error| HueClientError::JsonEncode {
        message: error.message,
    })
}

pub fn parse_hue_envelope(body: &[u8]) -> Result<HueEnvelope, HueClientError> {
    let value = parse_body(body)?;
    let JsonValue::Object(_) = value else {
        return Err(HueClientError::unexpected_json(
            "Hue v2 response envelope must be a JSON object",
        ));
    };

    let data = match object_field(&value, "data") {
        Some(JsonValue::Array(values)) => values.clone(),
        Some(_) => {
            return Err(HueClientError::unexpected_json(
                "Hue v2 envelope data field must be an array",
            ))
        }
        None => Vec::new(),
    };
    let errors = match object_field(&value, "errors") {
        Some(JsonValue::Array(values)) => parse_api_errors(values)?,
        Some(_) => {
            return Err(HueClientError::unexpected_json(
                "Hue v2 envelope errors field must be an array",
            ))
        }
        None => Vec::new(),
    };

    Ok(HueEnvelope { data, errors })
}

pub fn parse_registration_response(body: &[u8]) -> Result<HueRegistrationResult, HueClientError> {
    let value = parse_body(body)?;
    let JsonValue::Array(entries) = value else {
        return Err(HueClientError::unexpected_json(
            "Hue registration response must be a JSON array",
        ));
    };

    let mut errors = Vec::new();
    for entry in &entries {
        if let Some(success) = object_field(entry, "success") {
            let application_key = object_string_field(success, "username")
                .or_else(|| object_string_field(success, "application_key"))
                .ok_or_else(|| {
                    HueClientError::unexpected_json(
                        "Hue registration success is missing username/application_key",
                    )
                })?;
            return Ok(HueRegistrationResult {
                application_key: application_key.to_string(),
                client_key: object_string_field(success, "clientkey").map(str::to_string),
            });
        }

        if let Some(error) = object_field(entry, "error") {
            errors.push(parse_api_error(error)?);
        }
    }

    if errors.is_empty() {
        Err(HueClientError::unexpected_json(
            "Hue registration response contained no success or error entries",
        ))
    } else {
        Err(HueClientError::ApiErrors(errors))
    }
}

pub fn parse_lights_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueLightResource>, HueClientError> {
    let mut lights = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") != Some(HueResourceType::Light.as_hue_type()) {
            continue;
        }

        let update = parse_light_state_update(resource)?;
        let owner_device_id = update.owner_device_id.ok_or_else(|| {
            HueClientError::unexpected_json("Hue light resource is missing owner.rid")
        })?;
        let name = update
            .name
            .unwrap_or_else(|| update.id.as_str().to_string());

        lights.push(HueLightResource {
            id: update.id,
            owner_device_id,
            name,
            on: update.on,
            brightness: update.brightness,
            color_temperature_mirek: update.color_temperature_mirek,
        });
    }
    Ok(lights)
}

pub fn parse_grouped_lights_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueGroupedLightResource>, HueClientError> {
    let mut grouped_lights = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type")
            == Some(HueResourceType::GroupedLight.as_hue_type())
        {
            grouped_lights.push(parse_grouped_light_resource(resource)?);
        }
    }
    Ok(grouped_lights)
}

pub fn parse_rooms_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueRoomResource>, HueClientError> {
    let mut rooms = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Room.as_hue_type()) {
            rooms.push(parse_room_resource(resource)?);
        }
    }
    Ok(rooms)
}

pub fn parse_zones_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueZoneResource>, HueClientError> {
    let mut zones = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Zone.as_hue_type()) {
            zones.push(parse_zone_resource(resource)?);
        }
    }
    Ok(zones)
}

pub fn parse_scenes_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueSceneResource>, HueClientError> {
    let mut scenes = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Scene.as_hue_type()) {
            scenes.push(parse_scene_resource(resource)?);
        }
    }
    Ok(scenes)
}

pub fn parse_motion_resources_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueMotionResource>, HueClientError> {
    let mut motions = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Motion.as_hue_type()) {
            motions.push(parse_motion_resource(resource)?);
        }
    }
    Ok(motions)
}

pub fn parse_button_resources_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueButtonResource>, HueClientError> {
    let mut buttons = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Button.as_hue_type()) {
            buttons.push(parse_button_resource(resource)?);
        }
    }
    Ok(buttons)
}

pub fn parse_bridges_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueBridgeResource>, HueClientError> {
    let mut bridges = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Bridge.as_hue_type()) {
            bridges.push(parse_bridge_resource(resource)?);
        }
    }
    Ok(bridges)
}

pub fn parse_devices_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueDeviceResource>, HueClientError> {
    let mut devices = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Device.as_hue_type()) {
            devices.push(parse_device_resource(resource)?);
        }
    }
    Ok(devices)
}

pub fn parse_light_state_updates_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueLightStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Light.as_hue_type()) {
            updates.push(parse_light_state_update(resource)?);
        }
    }
    Ok(updates)
}

pub fn parse_grouped_light_state_updates_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueGroupedLightStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type")
            == Some(HueResourceType::GroupedLight.as_hue_type())
        {
            updates.push(parse_grouped_light_state_update(resource)?);
        }
    }
    Ok(updates)
}

pub fn parse_motion_state_updates_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueMotionStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Motion.as_hue_type()) {
            updates.push(parse_motion_state_update(resource)?);
        }
    }
    Ok(updates)
}

pub fn parse_button_state_updates_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueButtonStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for resource in &envelope.data {
        if object_string_field(resource, "type") == Some(HueResourceType::Button.as_hue_type()) {
            updates.push(parse_button_state_update(resource)?);
        }
    }
    Ok(updates)
}

pub fn parse_state_updates_from_envelope(
    envelope: &HueEnvelope,
) -> Result<Vec<HueStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for resource in &envelope.data {
        if let Some(update) = parse_state_update(resource)? {
            updates.push(update);
        }
    }
    Ok(updates)
}

pub fn parse_light_state_updates_from_event_batches(
    batches: &[HueEventStreamBatch],
) -> Result<Vec<HueLightStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for batch in batches {
        for event in &batch.events {
            for resource in &event.data {
                if object_string_field(resource, "type")
                    == Some(HueResourceType::Light.as_hue_type())
                {
                    updates.push(parse_light_state_update(resource)?);
                }
            }
        }
    }
    Ok(updates)
}

pub fn parse_grouped_light_state_updates_from_event_batches(
    batches: &[HueEventStreamBatch],
) -> Result<Vec<HueGroupedLightStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for batch in batches {
        for event in &batch.events {
            for resource in &event.data {
                if object_string_field(resource, "type")
                    == Some(HueResourceType::GroupedLight.as_hue_type())
                {
                    updates.push(parse_grouped_light_state_update(resource)?);
                }
            }
        }
    }
    Ok(updates)
}

pub fn parse_motion_state_updates_from_event_batches(
    batches: &[HueEventStreamBatch],
) -> Result<Vec<HueMotionStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for batch in batches {
        for event in &batch.events {
            for resource in &event.data {
                if object_string_field(resource, "type")
                    == Some(HueResourceType::Motion.as_hue_type())
                {
                    updates.push(parse_motion_state_update(resource)?);
                }
            }
        }
    }
    Ok(updates)
}

pub fn parse_button_state_updates_from_event_batches(
    batches: &[HueEventStreamBatch],
) -> Result<Vec<HueButtonStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for batch in batches {
        for event in &batch.events {
            for resource in &event.data {
                if object_string_field(resource, "type")
                    == Some(HueResourceType::Button.as_hue_type())
                {
                    updates.push(parse_button_state_update(resource)?);
                }
            }
        }
    }
    Ok(updates)
}

pub fn parse_state_updates_from_event_batches(
    batches: &[HueEventStreamBatch],
) -> Result<Vec<HueStateUpdate>, HueClientError> {
    let mut updates = Vec::new();
    for batch in batches {
        for event in &batch.events {
            for resource in &event.data {
                if let Some(update) = parse_state_update(resource)? {
                    updates.push(update);
                }
            }
        }
    }
    Ok(updates)
}

pub fn parse_event_stream(body: &[u8]) -> Result<Vec<HueEventStreamBatch>, HueClientError> {
    let mut decoder = HueEventStreamDecoder::new();
    let mut batches = decoder.feed(body)?;
    batches.extend(decoder.finish()?);
    Ok(batches)
}

fn parse_envelope_response(response: HueHttpResponse) -> Result<HueEnvelope, HueClientError> {
    ensure_success_status(&response)?;
    parse_hue_envelope(&response.body)?.ensure_success()
}

fn ensure_success_status(response: &HueHttpResponse) -> Result<(), HueClientError> {
    if (200..300).contains(&response.status) {
        return Ok(());
    }

    let errors = parse_hue_envelope(&response.body)
        .map(|envelope| envelope.errors)
        .unwrap_or_default();
    Err(HueClientError::HttpStatus {
        status: response.status,
        errors,
    })
}

fn parse_body(body: &[u8]) -> Result<JsonValue, HueClientError> {
    let text = std::str::from_utf8(body).map_err(|error| HueClientError::JsonDecode {
        message: error.to_string(),
    })?;
    parse_json(text).map_err(|error| HueClientError::JsonDecode {
        message: error.message,
    })
}

#[derive(Debug, Default)]
struct PartialSseEvent {
    sse_id: Option<String>,
    sse_event_type: Option<String>,
    retry_ms: Option<u64>,
    data_lines: Vec<String>,
    saw_field: bool,
}

impl PartialSseEvent {
    fn push_line(&mut self, line: &str) -> Result<(), HueClientError> {
        if line.starts_with(':') {
            return Ok(());
        }
        self.saw_field = true;
        let (field, value) = line.split_once(':').map_or((line, ""), |(field, value)| {
            (field, value.strip_prefix(' ').unwrap_or(value))
        });
        match field {
            "id" => self.sse_id = Some(value.to_string()),
            "event" => self.sse_event_type = Some(value.to_string()),
            "retry" => {
                self.retry_ms = Some(value.parse::<u64>().map_err(|error| {
                    HueClientError::unexpected_json(format!("invalid Hue SSE retry field: {error}"))
                })?);
            }
            "data" => self.data_lines.push(value.to_string()),
            _ => {}
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<Option<HueEventStreamBatch>, HueClientError> {
        if !self.saw_field {
            return Ok(None);
        }
        let sse_id = self.sse_id.take();
        let sse_event_type = self.sse_event_type.take();
        let retry_ms = self.retry_ms.take();
        let data = self.data_lines.join("\n");
        let events = if data.trim().is_empty() {
            Vec::new()
        } else {
            parse_event_stream_records(&data)?
        };
        *self = Self::default();
        Ok(Some(HueEventStreamBatch {
            sse_id,
            sse_event_type,
            retry_ms,
            events,
        }))
    }
}

fn parse_event_stream_records(data: &str) -> Result<Vec<HueEventRecord>, HueClientError> {
    let value = parse_json(data).map_err(|error| HueClientError::JsonDecode {
        message: error.message,
    })?;
    let JsonValue::Array(entries) = value else {
        return Err(HueClientError::unexpected_json(
            "Hue event-stream data field must be a JSON array",
        ));
    };
    entries.iter().map(parse_event_record).collect()
}

fn parse_event_record(value: &JsonValue) -> Result<HueEventRecord, HueClientError> {
    let JsonValue::Object(_) = value else {
        return Err(HueClientError::unexpected_json(
            "Hue event-stream entry must be a JSON object",
        ));
    };
    let data = match object_field(value, "data") {
        Some(JsonValue::Array(values)) => values.clone(),
        Some(_) => {
            return Err(HueClientError::unexpected_json(
                "Hue event-stream entry data field must be an array",
            ))
        }
        None => Vec::new(),
    };
    Ok(HueEventRecord {
        id: object_string_field(value, "id").map(str::to_string),
        event_type: object_string_field(value, "type").map(str::to_string),
        creation_time: object_string_field(value, "creationtime").map(str::to_string),
        data,
    })
}

fn parse_light_state_update(resource: &JsonValue) -> Result<HueLightStateUpdate, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue light resource is missing id"))?;
    let owner_device_id = object_field(resource, "owner")
        .and_then(|owner| object_string_field(owner, "rid"))
        .map(HueResourceId::trusted);
    let name = object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .map(str::to_string);
    let on = object_field(resource, "on").and_then(|on| object_bool_field(on, "on"));
    let brightness = object_field(resource, "dimming")
        .and_then(|dimming| object_field(dimming, "brightness"))
        .map(json_number_to_percent)
        .transpose()?;
    let color_temperature_mirek = object_field(resource, "color_temperature")
        .and_then(|color_temperature| object_field(color_temperature, "mirek"))
        .map(json_number_to_u16)
        .transpose()?;

    Ok(HueLightStateUpdate {
        id: HueResourceId::trusted(id),
        owner_device_id,
        name,
        on,
        brightness,
        color_temperature_mirek,
    })
}

fn parse_state_update(resource: &JsonValue) -> Result<Option<HueStateUpdate>, HueClientError> {
    let Some(resource_type) =
        object_string_field(resource, "type").map(HueResourceType::from_hue_type)
    else {
        return Ok(None);
    };
    match resource_type {
        HueResourceType::Light => parse_light_state_update(resource)
            .map(HueStateUpdate::from)
            .map(Some),
        HueResourceType::GroupedLight => parse_grouped_light_state_update(resource)
            .map(HueStateUpdate::from)
            .map(Some),
        HueResourceType::Motion => parse_motion_state_update(resource)
            .map(HueStateUpdate::from)
            .map(Some),
        HueResourceType::Button => parse_button_state_update(resource)
            .map(HueStateUpdate::from)
            .map(Some),
        _ => Ok(None),
    }
}

fn parse_grouped_light_state_update(
    resource: &JsonValue,
) -> Result<HueGroupedLightStateUpdate, HueClientError> {
    let id = object_string_field(resource, "id").ok_or_else(|| {
        HueClientError::unexpected_json("Hue grouped_light resource is missing id")
    })?;
    let owner = object_field(resource, "owner")
        .map(parse_resource_ref)
        .transpose()?;
    let name = object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .map(str::to_string);
    let on = object_field(resource, "on").and_then(|on| object_bool_field(on, "on"));
    let brightness = object_field(resource, "dimming")
        .and_then(|dimming| object_field(dimming, "brightness"))
        .map(json_number_to_percent)
        .transpose()?;

    Ok(HueGroupedLightStateUpdate {
        id: HueResourceId::trusted(id),
        owner,
        name,
        on,
        brightness,
    })
}

fn parse_bridge_resource(resource: &JsonValue) -> Result<HueBridgeResource, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue bridge resource is missing id"))?;
    let owner_device_id = object_field(resource, "owner")
        .and_then(|owner| object_string_field(owner, "rid"))
        .map(HueResourceId::trusted);
    let time_zone = object_field(resource, "time_zone")
        .and_then(|time_zone| object_string_field(time_zone, "time_zone"))
        .map(str::to_string);

    Ok(HueBridgeResource {
        id: HueResourceId::trusted(id),
        owner_device_id,
        bridge_id: object_string_field(resource, "bridge_id").map(str::to_string),
        time_zone,
    })
}

fn parse_grouped_light_resource(
    resource: &JsonValue,
) -> Result<HueGroupedLightResource, HueClientError> {
    let update = parse_grouped_light_state_update(resource)?;
    let owner = update
        .owner
        .ok_or_else(|| HueClientError::unexpected_json("Hue grouped_light is missing owner"))?;
    let name = update
        .name
        .clone()
        .unwrap_or_else(|| update.id.as_str().to_string());

    Ok(HueGroupedLightResource {
        id: update.id,
        owner,
        name,
        on: update.on,
        brightness: update.brightness,
    })
}

fn parse_room_resource(resource: &JsonValue) -> Result<HueRoomResource, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue room resource is missing id"))?;
    let (name, archetype) = parse_area_metadata(resource, id);
    Ok(HueRoomResource {
        id: HueResourceId::trusted(id),
        name,
        archetype,
        children: parse_optional_resource_refs(resource, "children")?,
        services: parse_optional_resource_refs(resource, "services")?,
    })
}

fn parse_zone_resource(resource: &JsonValue) -> Result<HueZoneResource, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue zone resource is missing id"))?;
    let (name, archetype) = parse_area_metadata(resource, id);
    Ok(HueZoneResource {
        id: HueResourceId::trusted(id),
        name,
        archetype,
        children: parse_optional_resource_refs(resource, "children")?,
        services: parse_optional_resource_refs(resource, "services")?,
    })
}

fn parse_area_metadata(resource: &JsonValue, fallback_name: &str) -> (String, Option<String>) {
    let metadata = object_field(resource, "metadata");
    let name = metadata
        .and_then(|metadata| object_string_field(metadata, "name"))
        .unwrap_or(fallback_name)
        .to_string();
    let archetype = metadata
        .and_then(|metadata| object_string_field(metadata, "archetype"))
        .map(str::to_string);
    (name, archetype)
}

fn parse_scene_resource(resource: &JsonValue) -> Result<HueSceneResource, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue scene resource is missing id"))?;
    let group = object_field(resource, "group")
        .ok_or_else(|| HueClientError::unexpected_json("Hue scene resource is missing group"))?;
    let name = object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .unwrap_or(id)
        .to_string();
    let actions = match object_field(resource, "actions") {
        Some(JsonValue::Array(values)) => values
            .iter()
            .map(parse_scene_action)
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(HueClientError::unexpected_json(
                "Hue scene actions field must be an array",
            ))
        }
        None => Vec::new(),
    };

    Ok(HueSceneResource {
        id: HueResourceId::trusted(id),
        group: parse_resource_ref(group)?,
        name,
        actions,
    })
}

fn parse_scene_action(value: &JsonValue) -> Result<HueSceneAction, HueClientError> {
    let target = object_field(value, "target")
        .ok_or_else(|| HueClientError::unexpected_json("Hue scene action is missing target"))?;
    let action = object_field(value, "action")
        .ok_or_else(|| HueClientError::unexpected_json("Hue scene action is missing action"))?;
    let on = object_field(action, "on").and_then(|on| object_bool_field(on, "on"));
    let brightness = object_field(action, "dimming")
        .and_then(|dimming| object_field(dimming, "brightness"))
        .map(json_number_to_percent)
        .transpose()?;
    let color_temperature_mirek = object_field(action, "color_temperature")
        .and_then(|color_temperature| object_field(color_temperature, "mirek"))
        .map(json_number_to_u16)
        .transpose()?;

    Ok(HueSceneAction {
        target: parse_resource_ref(target)?,
        on,
        brightness,
        color_temperature_mirek,
    })
}

fn parse_motion_state_update(resource: &JsonValue) -> Result<HueMotionStateUpdate, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue motion resource is missing id"))?;
    let owner_device_id = object_field(resource, "owner")
        .and_then(|owner| object_string_field(owner, "rid"))
        .map(HueResourceId::trusted);
    let name = object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .map(str::to_string);
    let motion =
        object_field(resource, "motion").and_then(|motion| object_bool_field(motion, "motion"));
    let motion_valid = object_field(resource, "motion")
        .and_then(|motion| object_bool_field(motion, "motion_valid"));

    Ok(HueMotionStateUpdate {
        id: HueResourceId::trusted(id),
        owner_device_id,
        name,
        motion,
        motion_valid,
    })
}

fn parse_motion_resource(resource: &JsonValue) -> Result<HueMotionResource, HueClientError> {
    let HueMotionStateUpdate {
        id,
        owner_device_id,
        name,
        motion,
        motion_valid,
    } = parse_motion_state_update(resource)?;
    let owner_device_id = owner_device_id.ok_or_else(|| {
        HueClientError::unexpected_json("Hue motion resource is missing owner.rid")
    })?;
    let name = name.unwrap_or_else(|| id.as_str().to_string());

    Ok(HueMotionResource {
        id,
        owner_device_id,
        name,
        motion,
        motion_valid,
    })
}

fn parse_button_state_update(resource: &JsonValue) -> Result<HueButtonStateUpdate, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue button resource is missing id"))?;
    let owner_device_id = object_field(resource, "owner")
        .and_then(|owner| object_string_field(owner, "rid"))
        .map(HueResourceId::trusted);
    let name = object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .map(str::to_string);
    let last_event = object_field(resource, "button")
        .and_then(|button| object_string_field(button, "last_event"))
        .map(str::to_string);

    Ok(HueButtonStateUpdate {
        id: HueResourceId::trusted(id),
        owner_device_id,
        name,
        last_event,
    })
}

fn parse_button_resource(resource: &JsonValue) -> Result<HueButtonResource, HueClientError> {
    let HueButtonStateUpdate {
        id,
        owner_device_id,
        name,
        last_event,
    } = parse_button_state_update(resource)?;
    let owner_device_id = owner_device_id.ok_or_else(|| {
        HueClientError::unexpected_json("Hue button resource is missing owner.rid")
    })?;
    let name = name.unwrap_or_else(|| id.as_str().to_string());

    Ok(HueButtonResource {
        id,
        owner_device_id,
        name,
        last_event,
    })
}

fn parse_resource_name(resource: &JsonValue, fallback_name: &str) -> String {
    object_field(resource, "metadata")
        .and_then(|metadata| object_string_field(metadata, "name"))
        .unwrap_or(fallback_name)
        .to_string()
}

fn parse_device_resource(resource: &JsonValue) -> Result<HueDeviceResource, HueClientError> {
    let id = object_string_field(resource, "id")
        .ok_or_else(|| HueClientError::unexpected_json("Hue device resource is missing id"))?;
    let name = parse_resource_name(resource, id);
    let product_data = object_field(resource, "product_data");
    let services = match object_field(resource, "services") {
        Some(JsonValue::Array(values)) => parse_resource_refs(values)?,
        Some(_) => {
            return Err(HueClientError::unexpected_json(
                "Hue device services field must be an array",
            ))
        }
        None => Vec::new(),
    };

    Ok(HueDeviceResource {
        id: HueResourceId::trusted(id),
        name,
        manufacturer: product_data
            .and_then(|data| object_string_field(data, "manufacturer_name"))
            .map(str::to_string),
        model: product_data
            .and_then(|data| object_string_field(data, "model_id"))
            .map(str::to_string),
        product_name: product_data
            .and_then(|data| object_string_field(data, "product_name"))
            .map(str::to_string),
        software_version: product_data
            .and_then(|data| object_string_field(data, "software_version"))
            .map(str::to_string),
        services,
    })
}

fn parse_optional_resource_refs(
    resource: &JsonValue,
    field_name: &str,
) -> Result<Vec<HueResourceRef>, HueClientError> {
    match object_field(resource, field_name) {
        Some(JsonValue::Array(values)) => parse_resource_refs(values),
        Some(_) => Err(HueClientError::unexpected_json(format!(
            "Hue resource {field_name} field must be an array"
        ))),
        None => Ok(Vec::new()),
    }
}

fn parse_resource_refs(values: &[JsonValue]) -> Result<Vec<HueResourceRef>, HueClientError> {
    values.iter().map(parse_resource_ref).collect()
}

fn parse_resource_ref(value: &JsonValue) -> Result<HueResourceRef, HueClientError> {
    let rid = object_string_field(value, "rid")
        .ok_or_else(|| HueClientError::unexpected_json("Hue resource ref is missing rid"))?;
    let rtype = object_string_field(value, "rtype")
        .ok_or_else(|| HueClientError::unexpected_json("Hue resource ref is missing rtype"))?;
    Ok(HueResourceRef::new(
        HueResourceType::from_hue_type(rtype),
        HueResourceId::trusted(rid),
    ))
}

fn parse_api_errors(values: &[JsonValue]) -> Result<Vec<HueApiError>, HueClientError> {
    values.iter().map(parse_api_error).collect()
}

fn parse_api_error(value: &JsonValue) -> Result<HueApiError, HueClientError> {
    let JsonValue::Object(_) = value else {
        return Err(HueClientError::unexpected_json(
            "Hue API error entry must be an object",
        ));
    };

    let description = object_string_field(value, "description")
        .map(str::to_string)
        .unwrap_or_else(|| "unknown Hue API error".to_string());
    Ok(HueApiError {
        error_type: object_field(value, "type").and_then(json_scalar_to_string),
        address: object_string_field(value, "address").map(str::to_string),
        description,
    })
}

fn object_field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a JsonValue> {
    match value {
        JsonValue::Object(fields) => fields
            .iter()
            .find(|(field_name, _)| field_name == name)
            .map(|(_, field_value)| field_value),
        _ => None,
    }
}

fn object_string_field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    match object_field(value, name) {
        Some(JsonValue::String(value)) => Some(value),
        _ => None,
    }
}

fn object_bool_field(value: &JsonValue, name: &str) -> Option<bool> {
    match object_field(value, name) {
        Some(JsonValue::Bool(value)) => Some(*value),
        _ => None,
    }
}

fn json_scalar_to_string(value: &JsonValue) -> Option<String> {
    match value {
        JsonValue::String(value) => Some(value.clone()),
        JsonValue::Number(JsonNumber::Integer(value)) => Some(value.to_string()),
        JsonValue::Number(JsonNumber::UInteger(value)) => Some(value.to_string()),
        JsonValue::Number(JsonNumber::Float(value)) => Some(value.to_string()),
        JsonValue::Bool(value) => Some(value.to_string()),
        JsonValue::Null | JsonValue::Array(_) | JsonValue::Object(_) => None,
    }
}

fn json_number_to_percent(value: &JsonValue) -> Result<u8, HueClientError> {
    let value = json_number_to_f64(value)?;
    if !(0.0..=100.0).contains(&value) || !value.is_finite() {
        return Err(HueClientError::unexpected_json(
            "Hue brightness must be a finite number in 0..=100",
        ));
    }
    validate_brightness(value.round() as u16).map_err(|error| {
        HueClientError::unexpected_json(format!("invalid Hue brightness: {error}"))
    })
}

fn json_number_to_u16(value: &JsonValue) -> Result<u16, HueClientError> {
    let value = json_number_to_f64(value)?;
    if !(0.0..=f64::from(u16::MAX)).contains(&value) || !value.is_finite() {
        return Err(HueClientError::unexpected_json(
            "Hue numeric field is outside u16 range",
        ));
    }
    Ok(value.round() as u16)
}

fn json_number_to_f64(value: &JsonValue) -> Result<f64, HueClientError> {
    match value {
        JsonValue::Number(JsonNumber::Integer(value)) => Ok(*value as f64),
        JsonValue::Number(JsonNumber::UInteger(value)) => Ok(*value as f64),
        JsonValue::Number(JsonNumber::Float(value)) => Ok(*value),
        _ => Err(HueClientError::unexpected_json(
            "expected Hue numeric field",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default)]
    struct RecordingTransport {
        requests: Vec<HueHttpRequest>,
        responses: Vec<HueHttpResponse>,
    }

    impl RecordingTransport {
        fn with_response(body: &'static str) -> Self {
            Self::with_responses(vec![HueHttpResponse::json(200, body.as_bytes())])
        }

        fn with_responses(responses: Vec<HueHttpResponse>) -> Self {
            Self {
                requests: Vec::new(),
                responses,
            }
        }
    }

    impl HueTransport for RecordingTransport {
        fn send(&mut self, request: HueHttpRequest) -> Result<HueHttpResponse, HueClientError> {
            self.requests.push(request);
            if self.responses.is_empty() {
                return Err(HueClientError::transport("no mock response queued"));
            }
            Ok(self.responses.remove(0))
        }
    }

    #[test]
    fn registration_request_uses_clip_v1_pairing_shape_without_app_key() {
        let request = registration_request("chief-of-staff", "desk").unwrap();

        assert_eq!(request.method, HueMethod::Post);
        assert_eq!(request.method_name(), "POST");
        assert_eq!(request.path, "/api");
        assert_eq!(request.header(HUE_APPLICATION_KEY_HEADER), None);
        assert_eq!(
            std::str::from_utf8(&request.body).unwrap(),
            r#"{"devicetype":"chief-of-staff#desk","generateclientkey":true}"#
        );
    }

    #[test]
    fn resource_snapshot_request_includes_application_key() {
        let request = resource_snapshot_request("app-key").unwrap();

        assert_eq!(request.method, HueMethod::Get);
        assert_eq!(request.path, "/clip/v2/resource");
        assert_eq!(request.header(HUE_APPLICATION_KEY_HEADER), Some("app-key"));
        assert!(!request.has_body());
    }

    #[test]
    fn command_requests_encode_structured_json_bodies() {
        let command = HueCommand::SetLightBrightness {
            light_id: HueResourceId::trusted("light-1"),
            brightness: 70,
        };
        let request = hue_request_to_http(command.to_request(), Some("app-key")).unwrap();

        assert_eq!(request.method, HueMethod::Put);
        assert_eq!(request.path, "/clip/v2/resource/light/light-1");
        assert_eq!(request.header("Content-Type"), Some(CONTENT_TYPE_JSON));
        assert_eq!(
            std::str::from_utf8(&request.body).unwrap(),
            r#"{"dimming":{"brightness":70}}"#
        );
    }

    #[test]
    fn command_requests_reject_invalid_brightness() {
        let command = HueCommand::SetLightBrightness {
            light_id: HueResourceId::trusted("light-1"),
            brightness: 255,
        };

        assert!(matches!(
            hue_request_to_http(command.to_request(), Some("app-key")),
            Err(HueClientError::InvalidRequest { .. })
        ));
    }

    #[test]
    fn client_sends_command_plan_in_order() {
        let plan = HueCommandPlan {
            target: HueResourceRef::new(HueResourceType::Light, HueResourceId::trusted("light-1")),
            commands: vec![
                HueCommand::SetLightOn {
                    light_id: HueResourceId::trusted("light-1"),
                    on: true,
                },
                HueCommand::SetLightBrightness {
                    light_id: HueResourceId::trusted("light-1"),
                    brightness: 42,
                },
            ],
            ignored_capability_ids: Vec::new(),
        };
        let transport = RecordingTransport::with_responses(vec![
            HueHttpResponse::json(200, br#"{"data":[{"rid":"on"}],"errors":[]}"#.to_vec()),
            HueHttpResponse::json(
                200,
                br#"{"data":[{"rid":"brightness"}],"errors":[]}"#.to_vec(),
            ),
        ]);
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let envelopes = client.send_command_plan(&plan).unwrap();
        let transport = client.into_transport();

        assert_eq!(envelopes.len(), 2);
        assert_eq!(
            object_string_field(&envelopes[0].data[0], "rid"),
            Some("on")
        );
        assert_eq!(
            object_string_field(&envelopes[1].data[0], "rid"),
            Some("brightness")
        );
        assert_eq!(transport.requests.len(), 2);
        assert_eq!(transport.requests[0].method, HueMethod::Put);
        assert_eq!(
            transport.requests[0].path,
            "/clip/v2/resource/light/light-1"
        );
        assert_eq!(
            std::str::from_utf8(&transport.requests[0].body).unwrap(),
            r#"{"on":{"on":true}}"#
        );
        assert_eq!(
            std::str::from_utf8(&transport.requests[1].body).unwrap(),
            r#"{"dimming":{"brightness":42}}"#
        );
    }

    #[test]
    fn client_empty_command_plan_is_noop_without_application_key() {
        let plan = HueCommandPlan::empty(HueResourceRef::new(
            HueResourceType::Light,
            HueResourceId::trusted("light-1"),
        ));
        let transport = RecordingTransport::default();
        let mut client = HueClient::new(HueClientConfig::default(), transport);

        let envelopes = client.send_command_plan(&plan).unwrap();
        let transport = client.into_transport();

        assert!(envelopes.is_empty());
        assert!(transport.requests.is_empty());
    }

    #[test]
    fn event_stream_request_uses_sse_accept_header() {
        let request = event_stream_request("app-key").unwrap();

        assert_eq!(request.method, HueMethod::Get);
        assert_eq!(request.path, "/eventstream/clip/v2");
        assert_eq!(request.header("Accept"), Some(ACCEPT_EVENT_STREAM));
        assert_eq!(request.header(HUE_APPLICATION_KEY_HEADER), Some("app-key"));
    }

    #[test]
    fn credential_bearing_debug_output_is_redacted() {
        let request = event_stream_request("raw-application-key").unwrap();
        let config = HueClientConfig::paired("raw-application-key");

        assert!(!format!("{request:?}").contains("raw-application-key"));
        assert!(!format!("{config:?}").contains("raw-application-key"));
    }

    #[test]
    fn parses_hue_event_stream_batches() {
        let batches = parse_event_stream(
            b": keepalive\nid: stream-1\nevent: update\nretry: 5000\ndata: [{\"creationtime\":\"2026-05-07T01:00:00Z\",\"data\":[{\"id\":\"light-1\",\"type\":\"light\",\"on\":{\"on\":true}}],\"id\":\"event-1\",\"type\":\"update\"}]\n\n",
        )
        .unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].sse_id.as_deref(), Some("stream-1"));
        assert_eq!(batches[0].sse_event_type.as_deref(), Some("update"));
        assert_eq!(batches[0].retry_ms, Some(5_000));
        assert_eq!(batches[0].events.len(), 1);
        assert_eq!(batches[0].events[0].id.as_deref(), Some("event-1"));
        assert_eq!(batches[0].events[0].event_type.as_deref(), Some("update"));
        assert_eq!(
            batches[0].events[0].creation_time.as_deref(),
            Some("2026-05-07T01:00:00Z")
        );
        assert_eq!(
            object_string_field(&batches[0].events[0].data[0], "id"),
            Some("light-1")
        );
    }

    #[test]
    fn event_stream_summary_counts_batches_records_and_resource_items() {
        let batches = parse_event_stream(
            b"id: stream-1\nevent: update\nretry: 5000\ndata: [{\"creationtime\":\"2026-05-07T01:00:00Z\",\"data\":[{\"id\":\"light-1\",\"type\":\"light\"},{\"id\":\"button-1\",\"type\":\"button\"},{\"id\":\"future-1\",\"type\":\"future_resource\"}],\"id\":\"event-1\",\"type\":\"update\"}]\n\ndata: [{\"id\":\"event-2\",\"type\":\"heartbeat\",\"data\":[]}]\n\n",
        )
        .unwrap();

        let summary = HueEventStreamSummary::from_batches(&batches);

        assert_eq!(
            summary,
            HueEventStreamSummary {
                total_batches: 2,
                batches_with_sse_id: 1,
                batches_with_sse_event_type: 1,
                batches_with_retry_hint: 1,
                total_event_records: 2,
                records_with_creation_time: 1,
                records_with_data: 1,
                empty_records: 1,
                total_resource_items: 3,
                bridge_resource_items: 0,
                device_resource_items: 0,
                light_resource_items: 1,
                grouped_light_resource_items: 0,
                room_resource_items: 0,
                zone_resource_items: 0,
                scene_resource_items: 0,
                motion_resource_items: 0,
                button_resource_items: 1,
                smart_scene_resource_items: 0,
                unknown_resource_items: 1,
                max_records_per_batch: 1,
            }
        );
        assert!(!summary.is_empty());
        assert!(summary.has_retry_hints());
        assert!(summary.has_resource_items());
        assert!(summary.has_empty_records());
        assert!(summary.has_unknown_resource_items());
        assert_eq!(summary.typed_resource_item_count(), 2);
        assert!(summary.has_typed_resource_items());
        assert!(summary.has_multiple_resource_types());

        let empty = HueEventStreamSummary::empty();
        assert!(empty.is_empty());
        assert!(!empty.has_retry_hints());
        assert!(!empty.has_resource_items());
        assert!(!empty.has_empty_records());
        assert!(!empty.has_unknown_resource_items());
        assert_eq!(empty.typed_resource_item_count(), 0);
        assert!(!empty.has_typed_resource_items());
        assert!(!empty.has_multiple_resource_types());
    }

    #[test]
    fn event_stream_decoder_emits_complete_batches_from_split_chunks() {
        let mut decoder = HueEventStreamDecoder::new();
        assert!(decoder.feed(b"id: stream-1\n").unwrap().is_empty());
        assert!(decoder.feed(b"event: update\n").unwrap().is_empty());
        assert!(decoder
            .feed(b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[")
            .unwrap()
            .is_empty());
        assert!(decoder
            .feed(b"{\"id\":\"light-1\",\"type\":\"light\",\"on\":{\"on\":true}}]}]\n")
            .unwrap()
            .is_empty());

        let batches = decoder.feed(b"\n").unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].sse_id.as_deref(), Some("stream-1"));
        assert_eq!(batches[0].sse_event_type.as_deref(), Some("update"));
        assert_eq!(batches[0].events[0].id.as_deref(), Some("event-1"));
        assert!(decoder.finish().unwrap().is_empty());
    }

    #[test]
    fn event_stream_decoder_flushes_final_frame_without_blank_line() {
        let mut decoder = HueEventStreamDecoder::new();

        assert!(decoder
            .feed(b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[]}]")
            .unwrap()
            .is_empty());
        let batches = decoder.finish().unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].events[0].event_type.as_deref(), Some("update"));
    }

    #[test]
    fn event_stream_decoder_accepts_crlf_boundaries() {
        let mut decoder = HueEventStreamDecoder::new();
        let batches = decoder
            .feed(b"id: stream-1\r\ndata: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[]}]\r\n\r\n")
            .unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].sse_id.as_deref(), Some("stream-1"));
        assert_eq!(batches[0].events.len(), 1);
    }

    #[test]
    fn parses_light_state_updates_from_event_stream_batches() {
        let batches = parse_event_stream(
            b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[{\"id\":\"light-1\",\"type\":\"light\",\"on\":{\"on\":false},\"dimming\":{\"brightness\":5},\"color_temperature\":{\"mirek\":250}}]}]\n\n",
        )
        .unwrap();

        let updates = parse_light_state_updates_from_event_batches(&batches).unwrap();

        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id.as_str(), "light-1");
        assert_eq!(updates[0].owner_device_id, None);
        assert_eq!(updates[0].name, None);
        assert_eq!(updates[0].on, Some(false));
        assert_eq!(updates[0].brightness, Some(5));
        assert_eq!(updates[0].color_temperature_mirek, Some(250));

        let deltas = updates[0].state_deltas();
        assert_eq!(deltas.len(), 3);
        assert_eq!(deltas[0].capability_id.as_str(), "light.on_off");
        assert_eq!(deltas[1].capability_id.as_str(), "light.brightness");
        assert_eq!(deltas[2].capability_id.as_str(), "light.color_temperature");
    }

    #[test]
    fn parses_grouped_light_state_updates_from_event_stream_batches() {
        let batches = parse_event_stream(
            b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[{\"id\":\"grouped-light-1\",\"type\":\"grouped_light\",\"on\":{\"on\":true},\"dimming\":{\"brightness\":67}}]}]\n\n",
        )
        .unwrap();

        let updates = parse_grouped_light_state_updates_from_event_batches(&batches).unwrap();

        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id.as_str(), "grouped-light-1");
        assert_eq!(updates[0].owner, None);
        assert_eq!(updates[0].name, None);
        assert_eq!(updates[0].on, Some(true));
        assert_eq!(updates[0].brightness, Some(67));

        let deltas = updates[0].state_deltas();
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].capability_id.as_str(), "light.on_off");
        assert_eq!(deltas[1].capability_id.as_str(), "light.brightness");
    }

    #[test]
    fn parses_motion_and_button_state_updates_from_event_stream_batches() {
        let batches = parse_event_stream(
            b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[{\"id\":\"motion-1\",\"type\":\"motion\",\"motion\":{\"motion\":true,\"motion_valid\":true}},{\"id\":\"button-1\",\"type\":\"button\",\"button\":{\"last_event\":\"short_release\"}}]}]\n\n",
        )
        .unwrap();

        let motions = parse_motion_state_updates_from_event_batches(&batches).unwrap();
        let buttons = parse_button_state_updates_from_event_batches(&batches).unwrap();

        assert_eq!(motions.len(), 1);
        assert_eq!(motions[0].id.as_str(), "motion-1");
        assert_eq!(motions[0].owner_device_id, None);
        assert_eq!(motions[0].motion, Some(true));
        assert_eq!(motions[0].motion_valid, Some(true));
        let motion_deltas = motions[0].state_deltas();
        assert_eq!(motion_deltas.len(), 1);
        assert_eq!(motion_deltas[0].capability_id.as_str(), "sensor.occupancy");

        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].id.as_str(), "button-1");
        assert_eq!(buttons[0].owner_device_id, None);
        assert_eq!(buttons[0].last_event.as_deref(), Some("short_release"));
        let button_deltas = buttons[0].state_deltas();
        assert_eq!(button_deltas.len(), 1);
        assert_eq!(button_deltas[0].capability_id.as_str(), "input.button");
    }

    #[test]
    fn parses_unified_state_updates_from_event_stream_batches() {
        let batches = parse_event_stream(
            b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[{\"id\":\"button-1\",\"type\":\"button\",\"button\":{\"last_event\":\"short_release\"}},{\"id\":\"grouped-light-1\",\"type\":\"grouped_light\",\"dimming\":{\"brightness\":67}},{\"id\":\"light-1\",\"type\":\"light\",\"on\":{\"on\":false}},{\"id\":\"motion-1\",\"type\":\"motion\",\"motion\":{\"motion\":true}}]}]\n\n",
        )
        .unwrap();

        let updates = parse_state_updates_from_event_batches(&batches).unwrap();

        assert_eq!(updates.len(), 4);
        assert!(matches!(updates[0], HueStateUpdate::Button(_)));
        assert!(matches!(updates[1], HueStateUpdate::GroupedLight(_)));
        assert!(matches!(updates[2], HueStateUpdate::Light(_)));
        assert!(matches!(updates[3], HueStateUpdate::Motion(_)));
        assert!(updates.iter().all(HueStateUpdate::has_state));
        assert_eq!(
            updates
                .iter()
                .flat_map(HueStateUpdate::state_deltas)
                .count(),
            4
        );
    }

    #[test]
    fn event_stream_parser_accepts_multiline_data() {
        let batches = parse_event_stream(
            b"data: [{\"id\":\"event-1\",\"type\":\"update\",\"data\":[]}\ndata: ,{\"id\":\"event-2\",\"type\":\"add\",\"data\":[]}]\n\n",
        )
        .unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].events.len(), 2);
        assert_eq!(batches[0].events[1].event_type.as_deref(), Some("add"));
    }

    #[test]
    fn event_stream_parser_rejects_invalid_data_shape() {
        assert!(matches!(
            parse_event_stream(b"data: {\"type\":\"update\"}\n\n"),
            Err(HueClientError::UnexpectedJson { .. })
        ));
    }

    #[test]
    fn client_sends_request_through_injected_transport() {
        let transport = RecordingTransport::with_response(r#"{"data":[],"errors":[]}"#);
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let envelope = client.get_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(envelope.data, Vec::new());
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource");
    }

    #[test]
    fn client_reads_device_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"device-1","type":"device","metadata":{"name":"Kitchen lamp"}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let devices = client.get_device_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id.as_str(), "device-1");
        assert_eq!(devices[0].name, "Kitchen lamp");
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/device");
    }

    #[test]
    fn client_reads_bridge_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"bridge-resource-1","type":"bridge","bridge_id":"001788fffeabcdef"}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let bridges = client.get_bridge_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(bridges.len(), 1);
        assert_eq!(bridges[0].id.as_str(), "bridge-resource-1");
        assert_eq!(bridges[0].bridge_id.as_deref(), Some("001788fffeabcdef"));
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/bridge");
    }

    #[test]
    fn client_reads_grouped_light_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"grouped-light-1","type":"grouped_light","owner":{"rid":"room-1","rtype":"room"}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let grouped_lights = client.get_grouped_light_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(grouped_lights.len(), 1);
        assert_eq!(grouped_lights[0].id.as_str(), "grouped-light-1");
        assert_eq!(grouped_lights[0].owner.resource_type, HueResourceType::Room);
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(
            transport.requests[0].path,
            "/clip/v2/resource/grouped_light"
        );
    }

    #[test]
    fn client_reads_grouped_light_state_updates_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"grouped-light-1","type":"grouped_light","metadata":{"name":"Kitchen"},"owner":{"rid":"room-1","rtype":"room"},"on":{"on":true},"dimming":{"brightness":84}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let updates = client.get_grouped_light_state_updates().unwrap();
        let transport = client.into_transport();

        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id.as_str(), "grouped-light-1");
        assert_eq!(updates[0].name.as_deref(), Some("Kitchen"));
        assert_eq!(updates[0].on, Some(true));
        assert_eq!(updates[0].brightness, Some(84));
        assert_eq!(updates[0].state_deltas().len(), 2);
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(
            transport.requests[0].path,
            "/clip/v2/resource/grouped_light"
        );
    }

    #[test]
    fn client_reads_unified_state_updates_through_single_snapshot_request() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"motion-1","type":"motion","motion":{"motion":false}},{"id":"light-1","type":"light","on":{"on":true}},{"id":"button-1","type":"button","button":{"last_event":"initial_press"}},{"id":"grouped-light-1","type":"grouped_light","dimming":{"brightness":84}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let updates = client.get_state_updates().unwrap();
        let transport = client.into_transport();

        assert_eq!(updates.len(), 4);
        assert_eq!(updates[0].resource_type(), HueResourceType::Motion);
        assert_eq!(updates[1].resource_type(), HueResourceType::Light);
        assert_eq!(updates[2].resource_type(), HueResourceType::Button);
        assert_eq!(updates[3].resource_type(), HueResourceType::GroupedLight);
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource");
    }

    #[test]
    fn client_reads_room_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"room-1","type":"room","metadata":{"name":"Kitchen","archetype":"kitchen"},"children":[{"rid":"device-1","rtype":"device"}],"services":[{"rid":"grouped-light-1","rtype":"grouped_light"}]}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let rooms = client.get_room_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].id.as_str(), "room-1");
        assert_eq!(rooms[0].name, "Kitchen");
        assert_eq!(rooms[0].archetype.as_deref(), Some("kitchen"));
        assert_eq!(rooms[0].children[0].resource_type, HueResourceType::Device);
        assert_eq!(
            rooms[0].grouped_light_service().unwrap().id.as_str(),
            "grouped-light-1"
        );
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/room");
    }

    #[test]
    fn client_reads_zone_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"zone-1","type":"zone","metadata":{"name":"Downstairs"},"children":[{"rid":"room-1","rtype":"room"}],"services":[{"rid":"grouped-light-1","rtype":"grouped_light"}]}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let zones = client.get_zone_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].id.as_str(), "zone-1");
        assert_eq!(zones[0].name, "Downstairs");
        assert_eq!(zones[0].children[0].resource_type, HueResourceType::Room);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/zone");
    }

    #[test]
    fn client_reads_scene_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"scene-1","type":"scene","metadata":{"name":"Dinner"},"group":{"rid":"room-1","rtype":"room"},"actions":[{"target":{"rid":"light-1","rtype":"light"},"action":{"on":{"on":true},"dimming":{"brightness":66},"color_temperature":{"mirek":366}}}]}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let scenes = client.get_scene_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].id.as_str(), "scene-1");
        assert_eq!(scenes[0].name, "Dinner");
        assert_eq!(scenes[0].group.resource_type, HueResourceType::Room);
        assert_eq!(scenes[0].actions.len(), 1);
        assert_eq!(scenes[0].actions[0].brightness, Some(66));
        assert_eq!(scenes[0].actions[0].color_temperature_mirek, Some(366));
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/scene");
    }

    #[test]
    fn client_reads_motion_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"motion-1","type":"motion","owner":{"rid":"device-1","rtype":"device"},"metadata":{"name":"Hallway motion"},"motion":{"motion":true,"motion_valid":true}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let motions = client.get_motion_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(motions.len(), 1);
        assert_eq!(motions[0].id.as_str(), "motion-1");
        assert_eq!(motions[0].owner_device_id.as_str(), "device-1");
        assert_eq!(motions[0].motion, Some(true));
        assert_eq!(motions[0].motion_valid, Some(true));
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/motion");
    }

    #[test]
    fn client_reads_button_collection_through_injected_transport() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"button-1","type":"button","owner":{"rid":"device-1","rtype":"device"},"metadata":{"name":"Dimmer button"},"button":{"last_event":"short_release"}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let buttons = client.get_button_resources().unwrap();
        let transport = client.into_transport();

        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].id.as_str(), "button-1");
        assert_eq!(buttons[0].owner_device_id.as_str(), "device-1");
        assert_eq!(buttons[0].last_event.as_deref(), Some("short_release"));
        assert_eq!(transport.requests[0].path, "/clip/v2/resource/button");
    }

    #[test]
    fn parses_registration_success() {
        let registration = parse_registration_response(
            br#"[{"success":{"username":"app-key","clientkey":"client-key"}}]"#,
        )
        .unwrap();

        assert_eq!(registration.application_key, "app-key");
        assert_eq!(registration.client_key.as_deref(), Some("client-key"));
    }

    #[test]
    fn parses_hue_v2_envelope_errors() {
        let envelope = parse_hue_envelope(
            br#"{"data":[],"errors":[{"type":7,"address":"/lights/1","description":"denied"}]}"#,
        )
        .unwrap();

        assert_eq!(envelope.errors.len(), 1);
        assert_eq!(envelope.errors[0].error_type.as_deref(), Some("7"));
        assert_eq!(envelope.errors[0].description, "denied");
    }

    #[test]
    fn builds_typed_snapshot_from_resource_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[
                {"id":"bridge-resource-1","type":"bridge","bridge_id":"001788fffeabcdef","owner":{"rid":"device-bridge","rtype":"device"},"time_zone":{"time_zone":"America/Los_Angeles"}},
                {"id":"device-1","type":"device","metadata":{"name":"Kitchen lamp"},"product_data":{"manufacturer_name":"Signify Netherlands B.V.","model_id":"LCA001","product_name":"Hue color lamp","software_version":"1.116.3"},"services":[{"rid":"light-1","rtype":"light"},{"rid":"button-1","rtype":"button"}]},
                {"id":"light-1","type":"light","metadata":{"name":"Kitchen"},"owner":{"rid":"device-1","rtype":"device"},"on":{"on":true},"dimming":{"brightness":42},"color_temperature":{"mirek":366}},
                {"id":"grouped-light-1","type":"grouped_light","metadata":{"name":"Kitchen group"},"owner":{"rid":"room-1","rtype":"room"},"on":{"on":true},"dimming":{"brightness":84}},
                {"id":"room-1","type":"room","metadata":{"name":"Kitchen","archetype":"kitchen"},"children":[{"rid":"device-1","rtype":"device"}],"services":[{"rid":"grouped-light-1","rtype":"grouped_light"}]},
                {"id":"zone-1","type":"zone","metadata":{"name":"Downstairs","archetype":"floor"},"children":[{"rid":"room-1","rtype":"room"}],"services":[{"rid":"grouped-light-1","rtype":"grouped_light"}]},
                {"id":"scene-1","type":"scene","metadata":{"name":"Dinner"},"group":{"rid":"room-1","rtype":"room"},"actions":[{"target":{"rid":"light-1","rtype":"light"},"action":{"on":{"on":true},"dimming":{"brightness":66},"color_temperature":{"mirek":366}}}]},
                {"id":"motion-1","type":"motion","metadata":{"name":"Hallway motion"},"owner":{"rid":"device-1","rtype":"device"},"motion":{"motion":false,"motion_valid":true}},
                {"id":"button-1","type":"button","metadata":{"name":"Dimmer button"},"owner":{"rid":"device-1","rtype":"device"},"button":{"last_event":"initial_press"}}
            ],"errors":[]}"#,
        )
        .unwrap();

        let snapshot = HueSnapshot::from_envelope(&envelope).unwrap();

        assert_eq!(snapshot.resource_count(), 9);
        assert!(!snapshot.is_empty());
        assert_eq!(
            snapshot.bridges[0].bridge_id.as_deref(),
            Some("001788fffeabcdef")
        );
        assert_eq!(snapshot.devices[0].id.as_str(), "device-1");
        assert_eq!(snapshot.lights[0].id.as_str(), "light-1");
        assert_eq!(snapshot.grouped_lights[0].id.as_str(), "grouped-light-1");
        assert_eq!(snapshot.rooms[0].id.as_str(), "room-1");
        assert_eq!(snapshot.zones[0].id.as_str(), "zone-1");
        assert_eq!(snapshot.scenes[0].id.as_str(), "scene-1");
        assert_eq!(snapshot.motions[0].id.as_str(), "motion-1");
        assert_eq!(snapshot.buttons[0].id.as_str(), "button-1");

        let summary = snapshot.summary();
        assert_eq!(
            summary,
            HueSnapshotSummary {
                total_resources: 9,
                bridge_resources: 1,
                device_resources: 1,
                light_resources: 1,
                grouped_light_resources: 1,
                room_resources: 1,
                zone_resources: 1,
                scene_resources: 1,
                motion_resources: 1,
                button_resources: 1,
                device_service_refs: 2,
                area_child_refs: 2,
                area_service_refs: 2,
                scene_actions: 1,
                stateful_scene_actions: 1,
                desired_scene_state_fields: 3,
                stateful_light_resources: 1,
                stateful_grouped_light_resources: 1,
                motion_resources_with_state: 1,
                button_resources_with_state: 1,
            }
        );
        assert!(!summary.is_empty());
        assert!(summary.has_lighting_resources());
        assert_eq!(summary.lighting_resource_count(), 2);
        assert!(summary.mixes_direct_and_grouped_light_resources());
        assert!(summary.has_area_resources());
        assert_eq!(summary.area_resource_count(), 2);
        assert!(summary.has_scene_actions());
        assert!(summary.has_relationship_refs());
        assert!(summary.has_scene_state_projection());
        assert!(summary.has_sensor_or_input_resources());
        assert_eq!(summary.sensor_or_input_resource_count(), 2);
        assert_eq!(summary.projectable_resource_count(), 5);
        assert!(summary.has_projectable_resources());
        assert!(summary.has_state_projection());
        assert!(!summary.has_partial_lighting_state_projection());
        let readiness = summary.readiness();
        assert_eq!(readiness.snapshot_summary, summary);
        assert_eq!(readiness.required_check_count, 7);
        assert_eq!(readiness.passed_check_count, 7);
        assert_eq!(readiness.missing_check_count, 0);
        assert!(readiness.bridge_identity_ready);
        assert!(readiness.lighting_surface_ready);
        assert!(readiness.relationship_refs_ready);
        assert!(readiness.scene_projection_ready);
        assert!(readiness.sensor_or_input_surface_ready);
        assert!(readiness.state_projection_ready);
        assert!(readiness.snapshot_ready);
        assert!(readiness.is_snapshot_ready());
        assert!(!readiness.has_missing_checks());
        assert!(!readiness.needs_bridge_identity());
        assert!(!readiness.needs_lighting_surface());
        assert!(!readiness.needs_relationship_refs());
        assert!(!readiness.needs_scene_projection());
        assert!(!readiness.needs_sensor_or_input_surface());
        assert!(!readiness.needs_state_projection());

        let empty = HueSnapshotSummary::empty();
        assert!(empty.is_empty());
        assert!(!empty.has_lighting_resources());
        assert_eq!(empty.lighting_resource_count(), 0);
        assert!(!empty.mixes_direct_and_grouped_light_resources());
        assert!(!empty.has_area_resources());
        assert_eq!(empty.area_resource_count(), 0);
        assert!(!empty.has_scene_actions());
        assert!(!empty.has_relationship_refs());
        assert!(!empty.has_scene_state_projection());
        assert!(!empty.has_sensor_or_input_resources());
        assert_eq!(empty.sensor_or_input_resource_count(), 0);
        assert_eq!(empty.projectable_resource_count(), 0);
        assert!(!empty.has_projectable_resources());
        assert!(!empty.has_state_projection());
        assert!(!empty.has_partial_lighting_state_projection());

        let partial_lighting = HueSnapshotSummary {
            light_resources: 2,
            grouped_light_resources: 1,
            stateful_light_resources: 1,
            ..HueSnapshotSummary::empty()
        };
        assert_eq!(partial_lighting.lighting_resource_count(), 3);
        assert!(partial_lighting.mixes_direct_and_grouped_light_resources());
        assert!(partial_lighting.has_partial_lighting_state_projection());
        let partial_readiness = HueSnapshotReadinessSummary::from_summary(partial_lighting);
        assert_eq!(partial_readiness.required_check_count, 7);
        assert_eq!(partial_readiness.passed_check_count, 3);
        assert_eq!(partial_readiness.missing_check_count, 4);
        assert!(!partial_readiness.bridge_identity_ready);
        assert!(partial_readiness.lighting_surface_ready);
        assert!(!partial_readiness.relationship_refs_ready);
        assert!(!partial_readiness.scene_projection_ready);
        assert!(!partial_readiness.sensor_or_input_surface_ready);
        assert!(partial_readiness.state_projection_ready);
        assert!(!partial_readiness.snapshot_ready);
        assert!(!partial_readiness.is_snapshot_ready());
        assert!(partial_readiness.has_missing_checks());
        assert!(partial_readiness.needs_bridge_identity());
        assert!(!partial_readiness.needs_lighting_surface());
        assert!(partial_readiness.needs_relationship_refs());
        assert!(partial_readiness.needs_scene_projection());
        assert!(partial_readiness.needs_sensor_or_input_surface());
        assert!(!partial_readiness.needs_state_projection());
    }

    #[test]
    fn client_reads_typed_snapshot_through_single_resource_request() {
        let transport = RecordingTransport::with_response(
            r#"{"data":[{"id":"light-1","type":"light","metadata":{"name":"Kitchen"},"owner":{"rid":"device-1","rtype":"device"},"on":{"on":true}}],"errors":[]}"#,
        );
        let mut client = HueClient::new(HueClientConfig::paired("app-key"), transport);

        let snapshot = client.get_snapshot().unwrap();
        let transport = client.into_transport();

        assert_eq!(snapshot.resource_count(), 1);
        assert_eq!(snapshot.lights[0].id.as_str(), "light-1");
        assert_eq!(transport.requests.len(), 1);
        assert_eq!(transport.requests[0].path, "/clip/v2/resource");
    }

    #[test]
    fn parses_light_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"light-1","type":"light","metadata":{"name":"Kitchen"},"owner":{"rid":"device-1","rtype":"device"},"on":{"on":true},"dimming":{"brightness":42},"color_temperature":{"mirek":366}},{"id":"room-1","type":"room"}],"errors":[]}"#,
        )
        .unwrap();

        let lights = parse_lights_from_envelope(&envelope).unwrap();

        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].id.as_str(), "light-1");
        assert_eq!(lights[0].owner_device_id.as_str(), "device-1");
        assert_eq!(lights[0].name, "Kitchen");
        assert_eq!(lights[0].on, Some(true));
        assert_eq!(lights[0].brightness, Some(42));
        assert_eq!(lights[0].color_temperature_mirek, Some(366));
    }

    #[test]
    fn parses_grouped_light_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"grouped-light-1","type":"grouped_light","metadata":{"name":"Kitchen"},"owner":{"rid":"room-1","rtype":"room"},"on":{"on":true},"dimming":{"brightness":84}},{"id":"light-1","type":"light"}],"errors":[]}"#,
        )
        .unwrap();

        let grouped_lights = parse_grouped_lights_from_envelope(&envelope).unwrap();

        assert_eq!(grouped_lights.len(), 1);
        assert_eq!(grouped_lights[0].id.as_str(), "grouped-light-1");
        assert_eq!(grouped_lights[0].name, "Kitchen");
        assert_eq!(grouped_lights[0].owner.resource_type, HueResourceType::Room);
        assert_eq!(grouped_lights[0].owner.id.as_str(), "room-1");
        assert_eq!(grouped_lights[0].on, Some(true));
        assert_eq!(grouped_lights[0].brightness, Some(84));

        let updates = parse_grouped_light_state_updates_from_envelope(&envelope).unwrap();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id.as_str(), "grouped-light-1");
        assert_eq!(
            updates[0].owner.as_ref().unwrap().resource_type,
            HueResourceType::Room
        );
        assert_eq!(updates[0].name.as_deref(), Some("Kitchen"));
        assert_eq!(updates[0].on, Some(true));
        assert_eq!(updates[0].brightness, Some(84));
    }

    #[test]
    fn grouped_light_parser_rejects_missing_owner() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"grouped-light-1","type":"grouped_light"}],"errors":[]}"#,
        )
        .unwrap();

        assert!(matches!(
            parse_grouped_lights_from_envelope(&envelope),
            Err(HueClientError::UnexpectedJson { .. })
        ));
    }

    #[test]
    fn parses_room_and_zone_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"room-1","type":"room","metadata":{"name":"Kitchen","archetype":"kitchen"},"children":[{"rid":"device-1","rtype":"device"}],"services":[{"rid":"grouped-light-1","rtype":"grouped_light"}]},{"id":"zone-1","type":"zone","metadata":{"name":"Downstairs","archetype":"floor"},"children":[{"rid":"room-1","rtype":"room"}],"services":[{"rid":"grouped-light-2","rtype":"grouped_light"}]}],"errors":[]}"#,
        )
        .unwrap();

        let rooms = parse_rooms_from_envelope(&envelope).unwrap();
        let zones = parse_zones_from_envelope(&envelope).unwrap();

        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].id.as_str(), "room-1");
        assert_eq!(rooms[0].archetype.as_deref(), Some("kitchen"));
        assert_eq!(rooms[0].children[0].id.as_str(), "device-1");
        assert_eq!(
            rooms[0].grouped_light_service().unwrap().id.as_str(),
            "grouped-light-1"
        );
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].children[0].resource_type, HueResourceType::Room);
        assert_eq!(
            zones[0].grouped_light_service().unwrap().id.as_str(),
            "grouped-light-2"
        );
    }

    #[test]
    fn parses_scene_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"scene-1","type":"scene","metadata":{"name":"Dinner"},"group":{"rid":"room-1","rtype":"room"},"actions":[{"target":{"rid":"light-1","rtype":"light"},"action":{"on":{"on":true},"dimming":{"brightness":66},"color_temperature":{"mirek":366}}},{"target":{"rid":"grouped-light-1","rtype":"grouped_light"},"action":{"on":{"on":false}}}]},{"id":"light-1","type":"light"}],"errors":[]}"#,
        )
        .unwrap();

        let scenes = parse_scenes_from_envelope(&envelope).unwrap();

        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].id.as_str(), "scene-1");
        assert_eq!(scenes[0].name, "Dinner");
        assert_eq!(scenes[0].group.id.as_str(), "room-1");
        assert_eq!(scenes[0].actions.len(), 2);
        assert_eq!(
            scenes[0].actions[0].target.resource_type,
            HueResourceType::Light
        );
        assert_eq!(scenes[0].actions[0].on, Some(true));
        assert_eq!(scenes[0].actions[0].brightness, Some(66));
        assert_eq!(scenes[0].actions[0].color_temperature_mirek, Some(366));
        assert_eq!(scenes[0].actions[1].on, Some(false));
    }

    #[test]
    fn scene_parser_rejects_malformed_actions() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"scene-1","type":"scene","group":{"rid":"room-1","rtype":"room"},"actions":{"target":{"rid":"light-1","rtype":"light"}}}],"errors":[]}"#,
        )
        .unwrap();

        assert!(matches!(
            parse_scenes_from_envelope(&envelope),
            Err(HueClientError::UnexpectedJson { .. })
        ));
    }

    #[test]
    fn parses_motion_and_button_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"motion-1","type":"motion","metadata":{"name":"Hallway motion"},"owner":{"rid":"device-1","rtype":"device"},"motion":{"motion":false,"motion_valid":true}},{"id":"button-1","type":"button","metadata":{"name":"Dimmer button"},"owner":{"rid":"device-1","rtype":"device"},"button":{"last_event":"initial_press"}},{"id":"light-1","type":"light"}],"errors":[]}"#,
        )
        .unwrap();

        let motions = parse_motion_resources_from_envelope(&envelope).unwrap();
        let buttons = parse_button_resources_from_envelope(&envelope).unwrap();

        assert_eq!(motions.len(), 1);
        assert_eq!(motions[0].id.as_str(), "motion-1");
        assert_eq!(motions[0].name, "Hallway motion");
        assert_eq!(motions[0].owner_device_id.as_str(), "device-1");
        assert_eq!(motions[0].motion, Some(false));
        assert_eq!(motions[0].motion_valid, Some(true));
        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].id.as_str(), "button-1");
        assert_eq!(buttons[0].name, "Dimmer button");
        assert_eq!(buttons[0].last_event.as_deref(), Some("initial_press"));
    }

    #[test]
    fn motion_and_button_parsers_reject_missing_owner() {
        let motion_envelope =
            parse_hue_envelope(br#"{"data":[{"id":"motion-1","type":"motion"}],"errors":[]}"#)
                .unwrap();
        let button_envelope =
            parse_hue_envelope(br#"{"data":[{"id":"button-1","type":"button"}],"errors":[]}"#)
                .unwrap();

        assert!(matches!(
            parse_motion_resources_from_envelope(&motion_envelope),
            Err(HueClientError::UnexpectedJson { .. })
        ));
        assert!(matches!(
            parse_button_resources_from_envelope(&button_envelope),
            Err(HueClientError::UnexpectedJson { .. })
        ));
    }

    #[test]
    fn parses_bridge_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"bridge-resource-1","type":"bridge","bridge_id":"001788fffeabcdef","owner":{"rid":"device-bridge","rtype":"device"},"time_zone":{"time_zone":"America/Los_Angeles"}},{"id":"device-1","type":"device"}],"errors":[]}"#,
        )
        .unwrap();

        let bridges = parse_bridges_from_envelope(&envelope).unwrap();

        assert_eq!(bridges.len(), 1);
        assert_eq!(bridges[0].id.as_str(), "bridge-resource-1");
        assert_eq!(
            bridges[0]
                .owner_device_id
                .as_ref()
                .map(HueResourceId::as_str),
            Some("device-bridge")
        );
        assert_eq!(bridges[0].bridge_id.as_deref(), Some("001788fffeabcdef"));
        assert_eq!(bridges[0].time_zone.as_deref(), Some("America/Los_Angeles"));
    }

    #[test]
    fn parses_device_resources_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"device-1","type":"device","metadata":{"name":"Kitchen lamp"},"product_data":{"manufacturer_name":"Signify Netherlands B.V.","model_id":"LCA001","product_name":"Hue color lamp","software_version":"1.116.3"},"services":[{"rid":"light-1","rtype":"light"},{"rid":"button-1","rtype":"button"}]},{"id":"light-1","type":"light"}],"errors":[]}"#,
        )
        .unwrap();

        let devices = parse_devices_from_envelope(&envelope).unwrap();

        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id.as_str(), "device-1");
        assert_eq!(devices[0].name, "Kitchen lamp");
        assert_eq!(
            devices[0].manufacturer.as_deref(),
            Some("Signify Netherlands B.V.")
        );
        assert_eq!(devices[0].model.as_deref(), Some("LCA001"));
        assert_eq!(devices[0].product_name.as_deref(), Some("Hue color lamp"));
        assert_eq!(devices[0].software_version.as_deref(), Some("1.116.3"));
        assert_eq!(devices[0].services.len(), 2);
        assert_eq!(devices[0].services[0].resource_type, HueResourceType::Light);
        assert_eq!(devices[0].services[0].id.as_str(), "light-1");
        assert_eq!(
            devices[0].services[1].resource_type,
            HueResourceType::Button
        );
    }

    #[test]
    fn device_resource_parser_rejects_malformed_services() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"device-1","type":"device","services":{"rid":"light-1","rtype":"light"}}],"errors":[]}"#,
        )
        .unwrap();

        assert!(matches!(
            parse_devices_from_envelope(&envelope),
            Err(HueClientError::UnexpectedJson { .. })
        ));
    }

    #[test]
    fn parses_light_state_updates_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"light-1","type":"light","on":{"on":true}},{"id":"room-1","type":"room"}],"errors":[]}"#,
        )
        .unwrap();

        let updates = parse_light_state_updates_from_envelope(&envelope).unwrap();

        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].id.as_str(), "light-1");
        assert_eq!(updates[0].on, Some(true));
        assert!(updates[0].has_state());
    }

    #[test]
    fn parses_unified_state_updates_from_snapshot_envelope() {
        let envelope = parse_hue_envelope(
            br#"{"data":[{"id":"light-1","type":"light","on":{"on":true}},{"id":"grouped-light-1","type":"grouped_light","dimming":{"brightness":84}},{"id":"motion-1","type":"motion","motion":{"motion":false}},{"id":"button-1","type":"button","button":{"last_event":"initial_press"}},{"id":"room-1","type":"room"}],"errors":[]}"#,
        )
        .unwrap();

        let updates = parse_state_updates_from_envelope(&envelope).unwrap();

        assert_eq!(updates.len(), 4);
        assert_eq!(
            updates[0].summary().resource.resource_type,
            HueResourceType::Light
        );
        assert_eq!(
            updates[1].summary().resource.resource_type,
            HueResourceType::GroupedLight
        );
        assert_eq!(
            updates[2].summary().resource.resource_type,
            HueResourceType::Motion
        );
        assert_eq!(
            updates[3].summary().resource.resource_type,
            HueResourceType::Button
        );
    }

    #[test]
    fn paired_client_requires_application_key() {
        let transport = RecordingTransport::default();
        let mut client = HueClient::new(HueClientConfig::default(), transport);

        assert_eq!(
            client.get_resources().unwrap_err(),
            HueClientError::MissingApplicationKey
        );
    }
}
