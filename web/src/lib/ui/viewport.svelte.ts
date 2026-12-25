/** Which of the two layouts there is room for, as a value the components can read. */
const query = matchMedia('(max-width: 760px)');
let phone = $state(query.matches);
query.addEventListener('change', () => (phone = query.matches));

export const viewport = {
	get phone() {
		return phone;
	}
};
