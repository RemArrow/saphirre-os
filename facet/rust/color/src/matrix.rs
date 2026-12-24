use std::array::from_fn;
use std::ops::Mul;

pub type Vector = [f64; 3];

/// Three by three, by rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [Vector; 3]);

impl Matrix {
    pub const IDENTITY: Matrix = Matrix::diagonal([1.0; 3]);

    pub const fn diagonal(d: Vector) -> Matrix { Matrix([[d[0], 0.0, 0.0], [0.0, d[1], 0.0], [0.0, 0.0, d[2]]]) }

    pub fn from_columns(columns: [Vector; 3]) -> Matrix { Matrix(from_fn(|row| from_fn(|column| columns[column][row]))) }

    /// Like `QMatrix4x4`, a matrix that has no inverse gives the identity.
    pub fn inverted(&self) -> Matrix {
        let m = &self.0;
        let cofactor = |row: usize, column: usize| {
            let (r1, r2, c1, c2) = ((row + 1) % 3, (row + 2) % 3, (column + 1) % 3, (column + 2) % 3);
            m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
        };
        let determinant: f64 = (0..3).map(|column| m[0][column] * cofactor(0, column)).sum();
        if determinant == 0.0 {
            return Matrix::IDENTITY;
        }
        Matrix(from_fn(|row| from_fn(|column| cofactor(column, row) / determinant)))
    }
}

impl Mul<Vector> for Matrix {
    type Output = Vector;
    fn mul(self, v: Vector) -> Vector { from_fn(|row| (0..3).map(|i| self.0[row][i] * v[i]).sum()) }
}

impl Mul for Matrix {
    type Output = Matrix;
    fn mul(self, other: Matrix) -> Matrix { Matrix(from_fn(|row| from_fn(|column| (0..3).map(|i| self.0[row][i] * other.0[i][column]).sum()))) }
}

/// A matrix and then an offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub matrix: Matrix,
    pub offset: Vector,
}

impl From<Matrix> for Affine {
    fn from(matrix: Matrix) -> Affine { Affine { matrix, offset: [0.0; 3] } }
}

impl Affine {
    pub fn apply(&self, v: Vector) -> Vector {
        let v = self.matrix * v;
        from_fn(|i| v[i] + self.offset[i])
    }

    /// Four by four, by columns: the way OpenGL and `QMatrix4x4` keep it.
    pub fn to_columns(&self) -> [f32; 16] {
        from_fn(|i| {
            let (column, row) = (i / 4, i % 4);
            match (row, column) {
                (3, 3) => 1.0,
                (3, _) => 0.0,
                (_, 3) => self.offset[row] as f32,
                _ => self.matrix.0[row][column] as f32,
            }
        })
    }
}
