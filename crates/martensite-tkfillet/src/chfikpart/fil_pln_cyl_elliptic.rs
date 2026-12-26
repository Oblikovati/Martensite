//! Exact revolved-ellipse particular case for an asymmetric fillet between a plane and a
//! cylinder along a circular rim (#699).
use super::common::{
    frame_normal, fwd_if, line2, oriented, set_interference, set_orientation, set_surf,
};
use super::fil_pln_cyl::{TorusFrame, circle_spine_point, revolution_side_u, torus_plane_side};
use crate::chfi_ds::SurfDataHandle;
use martensite_tkbool::top_ope_brep_ds::TopOpeBRepDSDataStructure;
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{
    GeomCircle, GeomCurve, GeomEllipse, GeomSurface, GeomSurfaceOfRevolution,
};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::elslib;
use martensite_tkmath::gp::{
    Axis1, Axis2, Axis3, Circle3, Cylinder3, Direction2, Direction3, Ellipse3, Plane3, Point2,
    Point3, Vector3,
};
use std::f64::consts::PI;

/// Builds the revolution frame for an elliptic plane-cylinder rim fillet with radial
/// setback `d_pln` on the plane and axial setback `d_cyl` on the cylinder; `None` when
/// the ellipse center would reach or cross the cylinder axis.
fn elliptic_frame(
    pln: &Plane3,
    cyl: &Cylinder3,
    (or1, or2): (Orientation, Orientation),
    (d_pln, d_cyl): (f64, f64),
    spine: &Circle3,
    first: f64,
) -> Result<Option<(TorusFrame, Direction3, Direction3)>, Failure> {
    let pos_pl = pln.position();
    let dp = oriented(frame_normal(&pos_pl)?, or1);
    let (u, v) = elslib::plane_parameters(pos_pl, cyl.location());
    let c_pln = elslib::plane_d0(u, v, pos_pl);
    let or = Point3::new(
        c_pln.x() + d_cyl * dp.x(),
        c_pln.y() + d_cyl * dp.y(),
        c_pln.z() + d_cyl * dp.z(),
    );
    let (pt_sp, dsp, uc, vc) = circle_spine_point(cyl, spine, first)?;
    let dx = Direction3::from_vector(Vector3::between(or, pt_sp))?;
    let dx = dp.crossed(dx.crossed(dp)?)?;
    let (_, vu, vv) = elslib::d1(uc, vc, cyl);
    let dc = oriented(Direction3::from_vector(vu.crossed(vv))?, or2);
    let dedans = dx.dot(dc) <= 0.;
    let rad = if dedans {
        cyl.radius() - d_pln
    } else {
        cyl.radius() + d_pln
    };
    if rad <= precision::confusion() {
        return Ok(None);
    }
    let dy = Direction3::from_vector(dsp)?;
    // Right-handed revolution axis so increasing U rotates from `dx` toward `dy` (`dsp`).
    let rev_dir = dx.crossed(dy)?;
    let ax = Axis3::new(or, rev_dir, dx)?;
    let tf = TorusFrame {
        ax,
        or,
        c_pln,
        c2d_pln: Point2::new(u, v),
        dx,
        dy,
        dsp,
        rad,
        dedans,
        c1sphere: false,
    };
    Ok(Some((tf, dp, rev_dir)))
}

/// Constructs the meridian ellipse running with increasing parameter `v` from Side 1 to
/// Side 2 over a quarter turn in `[0, 2*PI]`, returning `(ellipse, v_pln, v_cyl)`.
fn meridian_ellipse(
    center_mer: Point3,
    (u_axi, d_cyl): (Direction3, f64),
    (u_rad, d_pln): (Direction3, f64),
    plandab: bool,
) -> Result<(Ellipse3, f64, f64), Failure> {
    let ((e_start, a_start), (e_end, a_end)) = if plandab {
        ((u_axi, d_cyl), (u_rad, d_pln))
    } else {
        ((u_rad, d_pln), (u_axi, d_cyl))
    };
    let (ax2, major, minor, v_start, v_end) = if a_start >= a_end {
        let z_e = e_start.crossed(e_end)?;
        (
            Axis2::with_x_direction(center_mer, z_e, e_start)?,
            a_start,
            a_end,
            0.0,
            PI / 2.,
        )
    } else {
        let y_e = e_start.reversed();
        let z_e = e_end.crossed(y_e)?;
        (
            Axis2::with_x_direction(center_mer, z_e, e_end)?,
            a_end,
            a_start,
            3. * PI / 2.,
            2. * PI,
        )
    };
    let ellipse = Ellipse3::new(ax2, major, minor)?;
    let (v_pln, v_cyl) = if plandab {
        (v_start, v_end)
    } else {
        (v_end, v_start)
    };
    Ok((ellipse, v_pln, v_cyl))
}

/// Evaluates the unit normal `d1u x d1v` of `rev` at `(u = 0, v)`.
fn revolution_normal(rev: &GeomSurfaceOfRevolution, v: f64) -> Result<Direction3, Failure> {
    let d1 = rev.eval_d1(0., v)?;
    Direction3::from_vector(d1.d1u.crossed(d1.d1v))
}

/// Exact revolved-ellipse fillet between a plane and a coaxial cylinder along a circular
/// spine, with radial setback `d_pln` on the plane and axial setback `d_cyl` on the
/// cylinder (#699); returns `false` when the quarter-ellipse does not fit.
///
/// ```ignore
/// make_elliptic_fillet_pln_cyl_circle(
///     &mut ds, &data, (&pln, &cyl), (fu, lu), (or1, or2), (1.0, 3.0), &circ, 0.0, ofpl, true,
/// )?;
/// ```
#[allow(clippy::too_many_arguments)]
pub fn make_elliptic_fillet_pln_cyl_circle(
    dstr: &mut TopOpeBRepDSDataStructure,
    data: &SurfDataHandle,
    (pln, cyl): (&Plane3, &Cylinder3),
    (fu, lu): (f64, f64),
    ors: (Orientation, Orientation),
    (d_pln, d_cyl): (f64, f64),
    spine: &Circle3,
    first: f64,
    ofpl: Orientation,
    plandab: bool,
) -> Result<bool, Failure> {
    if d_pln <= precision::confusion() || d_cyl <= precision::confusion() {
        return Ok(false);
    }
    let Some((tf, dp, rev_dir)) = elliptic_frame(pln, cyl, ors, (d_pln, d_cyl), spine, first)?
    else {
        return Ok(false);
    };
    let center_mer = Point3::new(
        tf.or.x() + tf.rad * tf.dx.x(),
        tf.or.y() + tf.rad * tf.dx.y(),
        tf.or.z() + tf.rad * tf.dx.z(),
    );
    let u_rad = if tf.dedans { tf.dx } else { tf.dx.reversed() };
    let u_axi = dp.reversed();
    let (ellipse, v_pln, v_cyl) =
        meridian_ellipse(center_mer, (u_axi, d_cyl), (u_rad, d_pln), plandab)?;
    let meridian: Handle<dyn GeomCurve> =
        Handle::new(GeomEllipse::from_elips(ellipse)).into_upcast();
    let rev = GeomSurfaceOfRevolution::new(&meridian, Axis1::new(tf.or, rev_dir))?;
    let nor_pln = revolution_normal(&rev, v_pln)?;
    let nor_cyl = revolution_normal(&rev, v_cyl)?;
    set_surf(data, Handle::new(rev).into_upcast(), dstr);
    let df = oriented(frame_normal(&pln.position())?, ofpl);
    set_orientation(data, fwd_if(nor_pln.dot(df) > 0.));
    torus_plane_side(dstr, data, pln, &tf, nor_pln, v_pln, plandab, false)?;
    let cylrad = cyl.radius();
    let p_cyl = Point3::new(
        tf.or.x() + cylrad * tf.dx.x(),
        tf.or.y() + cylrad * tf.dx.y(),
        tf.or.z() + cylrad * tf.dx.z(),
    );
    let (u, vc, d2d, deru, derv) = revolution_side_u(cyl, p_cyl, (fu, lu), tf.dy, true);
    let norcyl = Direction3::from_vector(deru.crossed(derv))?;
    let pc_cyl = line2(Point2::new(u, vc), d2d);
    let mut circ_ax2 = tf.ax.ax2()?;
    circ_ax2.set_location(tf.or);
    let gc: Handle<dyn GeomCurve> =
        Handle::new(GeomCircle::from_circ(Circle3::new(circ_ax2, cylrad)?)).into_upcast();
    let trans = fwd_if((nor_cyl.dot(norcyl) <= 0.) != plandab);
    let pc_fil = line2(Point2::new(0., v_cyl), Direction2::X);
    set_interference(
        data,
        if plandab { 2 } else { 1 },
        &gc,
        trans,
        (&pc_cyl, &pc_fil),
        dstr,
    );
    Ok(true)
}
