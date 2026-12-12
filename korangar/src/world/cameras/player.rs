use cgmath::{Array, Deg, InnerSpace, Matrix4, Point3, Quaternion, Rad, Rotation, Rotation3, Vector3, Zero};

use super::{Camera, EXTENDED_CAMERA_DISTANCE, MAXIMUM_CAMERA_DISTANCE, MINIMUM_CAMERA_DISTANCE, SmoothedValue};
use crate::graphics::{ScreenSize, perspective_reverse_lh};

const ZOOM_SPEED: f32 = 1.0;
const ROTATION_SPEED: f32 = 0.005;
const PITCH_SPEED: f32 = 0.005;
const DEFAULT_DISTANCE: f32 = 300.0;
const DEFAULT_ANGLE: f32 = 0.0;
const DEFAULT_PITCH: f32 = 45_f32.to_radians();
const MINIMUM_PITCH: f32 = 25_f32.to_radians();
const EXTENDED_MINIMUM_PITCH: f32 = 12_f32.to_radians();
const MAXIMUM_PITCH: f32 = 65_f32.to_radians();
const VERTICAL_FOV: Deg<f32> = Deg(15.5);
const THRESHOLD: f32 = 0.01;
const LOOK_UP: Vector3<f32> = Vector3::new(0.0, 1.0, 0.0);

const ROTATION_SPEED_THRESHOLD: f32 = 0.02;
const ZOOM_SPEED_THRESHOLD: f32 = 20.0;

pub struct PlayerCamera {
    focus_point: Point3<SmoothedValue>,
    camera_position: Point3<f32>,
    view_direction: Vector3<f32>,
    view_angle: SmoothedValue,
    view_pitch: SmoothedValue,
    camera_distance: SmoothedValue,
    extended_zoom_active: bool,
    view_matrix: Matrix4<f32>,
    projection_matrix: Matrix4<f32>,
    view_projection_matrix: Matrix4<f32>,
}

impl PlayerCamera {
    pub fn new() -> Self {
        Self {
            focus_point: [SmoothedValue::new(0.0, THRESHOLD, 5.0); 3].into(),
            camera_position: Point3::from_value(0.0),
            view_direction: Vector3::zero(),
            view_angle: SmoothedValue::new(DEFAULT_ANGLE, THRESHOLD, 15.0),
            view_pitch: SmoothedValue::new(DEFAULT_PITCH, THRESHOLD, 15.0),
            camera_distance: SmoothedValue::new(DEFAULT_DISTANCE, THRESHOLD, 5.0),
            extended_zoom_active: false,
            view_matrix: Matrix4::zero(),
            projection_matrix: Matrix4::zero(),
            view_projection_matrix: Matrix4::zero(),
        }
    }

    pub fn set_focus_point(&mut self, position: Point3<f32>) {
        self.focus_point.x.set(position.x);
        self.focus_point.y.set(position.y);
        self.focus_point.z.set(position.z);
    }

    pub fn set_smoothed_focus_point(&mut self, position: Point3<f32>) {
        self.focus_point.x.set_desired(position.x);
        self.focus_point.y.set_desired(position.y);
        self.focus_point.z.set_desired(position.z);
    }

    pub fn soft_zoom(&mut self, zoom_factor: f32) {
        let maximum_distance = match self.extended_zoom_active {
            true => EXTENDED_CAMERA_DISTANCE,
            false => MAXIMUM_CAMERA_DISTANCE,
        };
        self.camera_distance
            .move_desired_clamp(zoom_factor * ZOOM_SPEED, MINIMUM_CAMERA_DISTANCE, maximum_distance);
    }

    pub fn soft_rotate(&mut self, rotation: f32) {
        self.view_angle.move_desired(rotation * ROTATION_SPEED);
    }

    pub fn soft_tilt(&mut self, tilt: f32, extended: bool) {
        let minimum_pitch = match extended {
            true => EXTENDED_MINIMUM_PITCH,
            false => MINIMUM_PITCH,
        };

        self.view_pitch.move_desired_clamp(tilt * PITCH_SPEED, minimum_pitch, MAXIMUM_PITCH);
    }

    pub fn toggle_extended_zoom(&mut self) {
        self.extended_zoom_active = !self.extended_zoom_active;

        if !self.extended_zoom_active {
            self.camera_distance
                .move_desired_clamp(0.0, MINIMUM_CAMERA_DISTANCE, MAXIMUM_CAMERA_DISTANCE);
        }
    }

    pub fn reset_rotation(&mut self) {
        self.view_angle.set_desired(DEFAULT_ANGLE);
    }

    pub fn reset_pitch_and_zoom(&mut self) {
        self.view_pitch.set_desired(DEFAULT_PITCH);
        self.camera_distance.set_desired(DEFAULT_DISTANCE);
    }

    pub fn is_rotating_or_zooming_fast(&self) -> bool {
        let rotation_velocity = self.view_angle.get_velocity();
        let pitch_velocity = self.view_pitch.get_velocity();
        let zoom_velocity = self.camera_distance.get_velocity();

        rotation_velocity > ROTATION_SPEED_THRESHOLD || pitch_velocity > ROTATION_SPEED_THRESHOLD || zoom_velocity > ZOOM_SPEED_THRESHOLD
    }

    pub fn update(&mut self, delta_time: f64) {
        self.focus_point.x.update(delta_time);
        self.focus_point.y.update(delta_time);
        self.focus_point.z.update(delta_time);
        self.camera_distance.update(delta_time);
        self.view_angle.update(delta_time);
        self.view_pitch.update(delta_time);

        let view_distance = self.camera_distance.get_current();
        let view_angle = self.view_angle.get_current();
        let view_pitch = self.view_pitch.get_current();

        let pitch_rotation = Quaternion::from_angle_x(Rad(view_pitch));
        let yaw_rotation = Quaternion::from_angle_y(Rad(view_angle));
        let rotation = yaw_rotation * pitch_rotation;
        let base_offset = Vector3::new(0.0, 0.0, -view_distance);
        let rotated_offset = rotation.rotate_vector(base_offset);

        self.camera_position = self.focus_point() + rotated_offset;
        self.view_direction = -rotated_offset.normalize();
    }
}

impl Camera for PlayerCamera {
    fn camera_position(&self) -> Point3<f32> {
        self.camera_position
    }

    fn focus_point(&self) -> Point3<f32> {
        self.focus_point.map(|component| component.get_current())
    }

    fn generate_view_projection(&mut self, window_size: ScreenSize) {
        let aspect_ratio = window_size.width / window_size.height;
        self.view_matrix = Matrix4::look_to_lh(self.camera_position, self.view_direction, LOOK_UP);
        self.projection_matrix = perspective_reverse_lh(VERTICAL_FOV, aspect_ratio);
        self.view_projection_matrix = self.projection_matrix * self.view_matrix;
    }

    fn look_up_vector(&self) -> Vector3<f32> {
        LOOK_UP
    }

    fn view_projection_matrices(&self) -> (Matrix4<f32>, Matrix4<f32>) {
        (self.view_matrix, self.projection_matrix)
    }

    fn view_projection_matrix(&self) -> Matrix4<f32> {
        self.view_projection_matrix
    }

    fn view_direction(&self) -> Vector3<f32> {
        self.view_direction
    }
}

#[cfg(test)]
mod tests {
    use cgmath::{EuclideanSpace, InnerSpace};

    use super::*;

    #[test]
    fn zoom_obeys_standard_and_extended_limits() {
        let mut camera = PlayerCamera::new();

        camera.soft_zoom(-10_000.0);
        camera.update(1.0);
        assert!((camera.camera_position.to_vec().magnitude() - MINIMUM_CAMERA_DISTANCE).abs() < 1e-3);

        camera.toggle_extended_zoom();
        camera.soft_zoom(10_000.0);
        camera.update(1.0);
        assert!((camera.camera_position.to_vec().magnitude() - EXTENDED_CAMERA_DISTANCE).abs() < 1e-3);
    }

    #[test]
    fn pitch_obeys_standard_and_extended_limits() {
        let mut camera = PlayerCamera::new();

        camera.soft_tilt(-10_000.0, false);
        camera.update(1.0);
        let pitch_sine = camera.camera_position.y / camera.camera_position.to_vec().magnitude();
        assert!((pitch_sine - 25_f32.to_radians().sin()).abs() < 1e-3);

        camera.soft_tilt(-10_000.0, true);
        camera.update(1.0);
        let pitch_sine = camera.camera_position.y / camera.camera_position.to_vec().magnitude();
        assert!((pitch_sine - 12_f32.to_radians().sin()).abs() < 1e-3);
    }
}
