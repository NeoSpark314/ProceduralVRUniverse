//! Arcade flight: speed follows height, so the same stick takes you from a canyon to orbit.
use glam::{DQuat, DVec3};
use pvu_world::system::System;

#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    /// Right, up, forward; each -1..1.
    pub thrust: DVec3,
    /// Pitch (nose up), yaw (left), roll (left); each -1..1.
    pub turn: DVec3,
    pub boost: bool,
}

pub struct Pilot {
    pub position: DVec3,
    pub rotation: DQuat,
    pub velocity: DVec3,
    spin: DVec3,
}

const CLEARANCE: f64 = 4.0;

impl Pilot {
    pub fn new(position: DVec3, rotation: DQuat) -> Self {
        Self { position, rotation, velocity: DVec3::ZERO, spin: DVec3::ZERO }
    }
    pub fn place(&mut self, position: DVec3, rotation: DQuat) {
        *self = Self::new(position, rotation);
    }

    pub fn step(&mut self, sys: &System, input: &Input, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        let b = &sys.bodies[sys.nearest(self.position)];
        let rel = self.position - b.position;
        let (r, up) = (rel.length(), rel.normalize());
        let ground = if r < b.radius() * 1.1 { b.ground(up) } else { 0.0 };
        let alt = (r - b.radius() - ground).max(1.0);

        // Comfort: turning eases in and out.
        let ease = 1.0 - (-dt * 5.0).exp();
        self.spin += (input.turn.clamp(DVec3::NEG_ONE, DVec3::ONE) * DVec3::new(0.9, 0.7, 1.1) - self.spin) * ease;
        self.rotation = (self.rotation * DQuat::from_scaled_axis(self.spin * dt)).normalize();

        let top = 60.0 + alt * 0.55;
        let want = self.rotation * (input.thrust.clamp(DVec3::NEG_ONE, DVec3::ONE) * DVec3::new(0.6, 0.6, -1.0)) * top * if input.boost { 2.5 } else { 1.0 };
        self.velocity += (want - self.velocity) * (1.0 - (-dt * 1.6).exp());
        self.position += self.velocity * dt;

        // Slide along giant rocks.
        if sys.nearest(self.position) == sys.home {
            let solid = |p: DVec3| sys.rocks.solid(b.radius(), p - b.position, 12.0);
            if solid(self.position) {
                let old = b.position + rel;
                let free: DVec3 = [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z].into_iter().filter(|d| !solid(self.position + *d * 40.0)).sum();
                let n = free.normalize_or(up);
                self.velocity -= n * self.velocity.dot(n).min(0.0);
                let slid = old + self.velocity * dt;
                self.position = if solid(slid) { old } else { slid };
            }
        }

        // Follow the curve of the planet and level the wings near the ground.
        let rel = self.position - b.position;
        let new_up = rel.normalize();
        let near = (1.0 - alt / (b.radius() * 0.25)).clamp(0.0, 1.0);
        if near > 0.0 {
            self.rotation = DQuat::from_rotation_arc(up, new_up) * self.rotation;
            let (fwd, right) = (self.rotation * DVec3::NEG_Z, self.rotation * DVec3::X);
            if input.turn.z == 0.0 && fwd.dot(new_up).abs() < 0.9 {
                let tilt = right.dot(new_up).clamp(-1.0, 1.0).asin();
                let flip = if (self.rotation * DVec3::Y).dot(new_up) < 0.0 { -1.0 } else { 1.0 };
                self.rotation = (self.rotation * DQuat::from_rotation_z(-tilt * flip * near * (1.0 - (-dt * 1.2).exp()))).normalize();
            }
        }
        let floor = b.radius() + if rel.length() < b.radius() * 1.1 { b.ground(new_up) } else { 0.0 } + CLEARANCE;
        if rel.length() < floor {
            self.position = b.position + new_up * floor;
            self.velocity -= new_up * self.velocity.dot(new_up).min(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_fly_into_the_ground() {
        let sys = System::new(1);
        let (p, _) = crate::routes::start(&sys);
        let b = &sys.bodies[sys.home];
        let up = (p - b.position).normalize();
        let mut pilot = Pilot::new(p, crate::look(-up, up.any_orthonormal_vector()));
        for _ in 0..1500 {
            pilot.step(&sys, &Input { thrust: DVec3::Z, boost: true, ..Default::default() }, 1.0 / 90.0);
        }
        let rel = pilot.position - b.position;
        let h = rel.length() - b.radius() - b.ground(rel.normalize());
        assert!((CLEARANCE - 0.1..50.0).contains(&h), "{h}");
    }

    #[test]
    fn reaches_space_without_a_mode_switch() {
        let sys = System::new(1);
        let (p, _) = crate::routes::start(&sys);
        let b = &sys.bodies[sys.home];
        let up = (p - b.position).normalize();
        let mut pilot = Pilot::new(p, crate::look(up, up.any_orthonormal_vector()));
        for _ in 0..90 * 20 {
            pilot.step(&sys, &Input { thrust: DVec3::Z, ..Default::default() }, 1.0 / 90.0);
        }
        assert!((pilot.position - b.position).length() > b.radius() * 1.5);
    }
}
