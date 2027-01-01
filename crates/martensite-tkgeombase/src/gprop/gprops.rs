//! `GProps`: the global properties of a compound geometric system.
use super::{PrincipalProps, h_operator};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::{self, Axis1, Matrix3, Point3, Vector3, Xyz};
use martensite_tkmath::math::{Jacobi, Matrix};

/// `GProps`: mass, centre of mass and inertia accumulated relative to a
/// system location; components are composed with [`GProps::add`].
///
/// `g` is the centre of mass *relative to* the location (the retained protected
/// member), `inertia` the quadratic moments at the location. The protected members are
/// public fields so that the derived frameworks of other toolkits can write them
/// (docs/topalgo-design.md section 9).
///
/// ```
/// use martensite_tkgeombase::gprop::{GProps, PGProps};
/// use martensite_tkmath::gp::Point3;
/// let mut points = PGProps::new();
/// points.add_point(Point3::new(2.0, 0.0, 0.0));
/// let mut system = GProps::new();
/// system.add(&points, 3.0).unwrap();
/// assert_eq!(system.mass(), 3.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GProps {
    /// `g` (protected natively): the centre of mass relative to `loc`. The frameworks
    /// that derive from `GProps` in other toolkits (BRepGProp) write it, so it is
    /// public here.
    pub g: Point3,
    /// `loc` (protected natively): the point the inertia is accumulated at.
    pub loc: Point3,
    /// `dim` (protected natively): the mass.
    pub dim: f64,
    /// `inertia` (protected natively): the quadratic moments at `loc`.
    pub inertia: Matrix3,
    /// Relative static (first) moment about `loc` retained when `|dim| < 1.0e-20`,
    /// and `(0, 0, 0)` otherwise (#731).
    pub residual_moment: Xyz,
}

impl GProps {
    /// `GProps()`: an empty system located at the origin; `GProps::new()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `GProps(SystemLocation)`: an empty system accumulating its inertia at
    /// `system_location`; `GProps::with_location(p)`.
    pub fn with_location(system_location: Point3) -> Self {
        Self {
            loc: system_location,
            ..Self::default()
        }
    }

    /// `Add(Item, Density = 1.0)`: compose the properties of `item` with the density
    /// `density`, moving its inertia to this location by Huygens' theorem;
    /// domain failure when `density <= gp::Resolution()`;
    /// `system.add(&component, 1.0)?`.
    pub fn add(&mut self, item: &GProps, density: f64) -> Result<(), Failure> {
        if density <= gp::resolution() {
            return Err(Failure::with_type(
                "Standard_DomainError",
                &format!("GProp_GProps::Add: Density = {density}; expected > gp::Resolution()"),
                "",
            ));
        }
        if self.loc.distance(&item.loc) <= gp::resolution() {
            self.add_same_location(item, density);
        } else {
            self.add_shifted_location(item, density);
        }
        Ok(())
    }

    fn add_same_location(&mut self, item: &GProps, density: f64) {
        let mut weighted: Xyz = item.g.xyz() * (item.dim * density);
        if item.residual_moment != Xyz::default() {
            weighted += item.residual_moment * density;
        }
        self.add_centre(weighted, item.dim * density);
        self.inertia += item.inertia * density;
    }

    fn add_shifted_location(&mut self, item: &GProps, density: f64) {
        let item_loc: Xyz = self.loc.xyz() - item.loc.xyz();
        let item_g: Xyz = item.loc.xyz() + item.g.xyz();
        let mut weighted: Xyz = (item.g.xyz() - item_loc) * (item.dim * density);
        if item.residual_moment != Xyz::default() {
            weighted += item.residual_moment * density;
        }
        self.add_centre(weighted, item.dim * density);
        self.inertia += item.inertia_at(Point3::from(item_g), self.loc) * density;
    }

    fn relative_static_moment(&self) -> Xyz {
        let moment: Xyz = self.g.xyz() * self.dim;
        if self.residual_moment == Xyz::default() {
            moment
        } else {
            moment + self.residual_moment
        }
    }

    // The new relative centre of mass after adding the weighted centre `weighted`
    // of mass `mass`; retains the static moment in `residual_moment` below 1e-20.
    fn add_centre(&mut self, weighted: Xyz, mass: f64) {
        let mut sum: Xyz = weighted;
        sum += self.relative_static_moment();
        self.dim += mass;
        if self.dim.abs() >= 1.0e-20 {
            sum /= self.dim;
            self.g.set_xyz(sum);
            self.residual_moment = Xyz::default();
        } else {
            self.g.set_coordinates(0.0, 0.0, 0.0);
            self.residual_moment = sum;
        }
    }

    // The inertia of this item moved to `location`: back to the centre of mass
    // `item_g` (skipped when the relative centre is at the item location), then to
    // `location`, plus the dipole cross-operator when `residual_moment` is nonzero.
    fn inertia_at(&self, item_g: Point3, location: Point3) -> Matrix3 {
        let mut item_inertia: Matrix3 = self.inertia;
        if self.g.xyz().modulus() > gp::resolution() {
            item_inertia -= h_operator(item_g, self.loc, self.dim);
        }
        let mut shifted: Matrix3 = item_inertia + h_operator(item_g, location, self.dim);
        if self.residual_moment != Xyz::default() {
            shifted += dipole_operator(self.residual_moment, self.loc.xyz() - location.xyz());
        }
        shifted
    }

    /// `Mass()`: the mass (length, area or volume times density); `system.mass()`.
    pub fn mass(&self) -> f64 {
        self.dim
    }

    /// `CentreOfMass()`: the absolute centre of mass; `system.centre_of_mass()`.
    pub fn centre_of_mass(&self) -> Point3 {
        Point3::from(self.loc.xyz() + self.g.xyz())
    }

    /// `MatrixOfInertia()`: the stored inertia minus the Huygens operator of the
    /// *relative* centre with respect to the origin; `system.matrix_of_inertia()`.
    pub fn matrix_of_inertia(&self) -> Matrix3 {
        self.inertia - h_operator(self.g, gp::origin(), self.dim)
    }

    /// `StaticMoments(Ix, Iy, Iz)`: the absolute first moments about the origin;
    /// `let (ix, iy, iz) = system.static_moments();`.
    pub fn static_moments(&self) -> (f64, f64, f64) {
        let g: Xyz = self.loc.xyz() + self.g.xyz();
        let mut moments: Xyz = Xyz::new(g.x() * self.dim, g.y() * self.dim, g.z() * self.dim);
        if self.residual_moment != Xyz::default() {
            moments += self.residual_moment;
        }
        (moments.x(), moments.y(), moments.z())
    }

    /// `MomentOfInertia(A)`: the moment of inertia about the axis `axis`;
    /// `system.moment_of_inertia(axis)`.
    pub fn moment_of_inertia(&self, axis: Axis1) -> f64 {
        let direction: Xyz = axis.direction().xyz();
        if self.loc.distance(&axis.location()) <= gp::resolution() {
            return direction.dot(self.inertia * direction);
        }
        let mut axis_inertia: Matrix3 =
            self.matrix_of_inertia() + h_operator(self.centre_of_mass(), axis.location(), self.dim);
        if self.residual_moment != Xyz::default() {
            axis_inertia +=
                dipole_operator(self.residual_moment, self.loc.xyz() - axis.location().xyz());
        }
        direction.dot(axis_inertia * direction)
    }

    /// `RadiusOfGyration(A)`: `sqrt(MomentOfInertia(A) / Mass())`;
    /// `system.radius_of_gyration(axis)`.
    pub fn radius_of_gyration(&self, axis: Axis1) -> f64 {
        (self.moment_of_inertia(axis) / self.dim).sqrt()
    }

    /// `PrincipalProperties()`: the eigenvalues and eigenvectors of the matrix of
    /// inertia (Jacobi, not-done failure when it does not converge);
    /// `system.principal_properties()?`.
    pub fn principal_properties(&self) -> Result<PrincipalProps, Failure> {
        let axis_inertia: Matrix3 = self.matrix_of_inertia();
        let mut diag: Matrix<'static> = Matrix::with_bounds(1, 3, 1, 3).unwrap();
        for j in 1..=3 {
            for i in 1..=3 {
                *diag.change_value(i, j)? = axis_inertia.value(i, j)?;
            }
        }
        let jacobi = Jacobi::new(&diag)?;
        let moments: [f64; 3] = [jacobi.value(1)?, jacobi.value(2)?, jacobi.value(3)?];
        let vectors: &Matrix<'static> = jacobi.vectors()?;
        let mut axes: [Vector3; 3] = [Vector3::default(); 3];
        for (k, axis) in axes.iter_mut().enumerate() {
            let col: i32 = k as i32 + 1;
            *axis = Vector3::new(
                *vectors.value(1, col)?,
                *vectors.value(2, col)?,
                *vectors.value(3, col)?,
            );
        }
        let radii: [f64; 3] = moments.map(|moment| self.gyration_radius(moment));
        Ok(PrincipalProps::new(
            moments,
            radii,
            axes,
            self.centre_of_mass(),
        ))
    }

    // `sqrt(|I / dim|)`, 0 for a null mass (a single point).
    fn gyration_radius(&self, moment: f64) -> f64 {
        if self.dim == 0.0 {
            return 0.0;
        }
        (moment / self.dim).abs().sqrt()
    }
}

// Generalized Huygens cross-term `2(S . delta) I - S x delta - delta x S`
// when shifting a static moment dipole `moment` by `shift = L_old - L_new`.
fn dipole_operator(moment: Xyz, shift: Xyz) -> Matrix3 {
    let ixx: f64 = 2.0 * (moment.y() * shift.y() + moment.z() * shift.z());
    let iyy: f64 = 2.0 * (moment.x() * shift.x() + moment.z() * shift.z());
    let izz: f64 = 2.0 * (moment.x() * shift.x() + moment.y() * shift.y());
    let ixy: f64 = -(moment.x() * shift.y() + shift.x() * moment.y());
    let ixz: f64 = -(moment.x() * shift.z() + shift.x() * moment.z());
    let iyz: f64 = -(moment.y() * shift.z() + shift.y() * moment.z());
    Matrix3::from_columns(
        Xyz::new(ixx, ixy, ixz),
        Xyz::new(ixy, iyy, iyz),
        Xyz::new(ixz, iyz, izz),
    )
}

#[cfg(test)]
#[path = "gprops_tests.rs"]
mod tests;
